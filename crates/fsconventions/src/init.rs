//! Generates a `conventions.toml` from detected Cargo and npm packages.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Component, Path, PathBuf};

use ignore::WalkBuilder;
use toml_edit::{DocumentMut, Item, Table};

use crate::{discover_config, worktree_root};

/// A top-level `conventions.toml` table that init can write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    /// The `[commit]` table.
    Commit,
    /// The `[[changelog.sections]]` tables.
    Changelog,
    /// The `[version]` table and its package subtables.
    Version,
}

impl Section {
    /// Every section, in canonical order.
    pub const ALL: [Self; 3] = [Self::Commit, Self::Changelog, Self::Version];

    const fn name(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Changelog => "changelog",
            Self::Version => "version",
        }
    }

    /// Parses one `--with` section name; `all` is expanded by [`parse_sections`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] for an empty or unknown name.
    pub fn from_name(name: &str) -> Result<Self, Error> {
        match name {
            "commit" => Ok(Self::Commit),
            "changelog" => Ok(Self::Changelog),
            "version" => Ok(Self::Version),
            "" => Err(Error::Config(format!(
                "--with expects a section name: {SECTION_NAMES}"
            ))),
            _ => Err(Error::Config(format!(
                "unknown section `{name}`; expected {SECTION_NAMES}"
            ))),
        }
    }
}

const SECTION_NAMES: &str = "commit, changelog, version, or all";

/// Parses a comma-separated `--with` value, expanding `all`.
///
/// The result keeps input order and may repeat; [`run`] deduplicates and sorts
/// sections into canonical order.
///
/// # Errors
///
/// Returns [`Error::Config`] for an empty or unknown item.
pub fn parse_sections(value: &str) -> Result<Vec<Section>, Error> {
    let mut sections = Vec::new();
    for item in value.split(',') {
        let name = item.trim();
        if name == "all" {
            sections.extend_from_slice(&Section::ALL);
        } else {
            sections.push(Section::from_name(name)?);
        }
    }
    Ok(sections)
}

/// Inputs for [`run`].
pub struct Options<'a> {
    /// The working directory the repository and config are resolved from.
    pub cwd: &'a Path,
    /// An explicit config path, resolved like config loading does.
    pub config: Option<&'a Path>,
    /// The sections to write; duplicates collapse and order is irrelevant.
    pub sections: Vec<Section>,
    /// Whether an existing config file may be overwritten.
    pub force: bool,
    /// Whether to print the generated document instead of writing it.
    pub dry_run: bool,
}

/// Errors produced while generating a config.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The invocation or config file is invalid.
    #[error("{0}")]
    Config(String),
    /// A detected package conflicts with another package or the write target.
    #[error("{0}")]
    Repository(String),
    /// A file or prompt operation failed.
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

const CARGO_DEPENDENCY_TABLES: [&str; 6] = [
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "target.*.dependencies",
    "target.*.dev-dependencies",
    "target.*.build-dependencies",
];

const NPM_DEPENDENCY_TABLES: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

struct Target {
    path: PathBuf,
    label: String,
    root: PathBuf,
}

struct ExistingConfig {
    text: String,
    table: toml::Table,
    config: crate::Config,
}

const ECOSYSTEMS: [Kind; 2] = [Kind::Cargo, Kind::Npm];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Cargo,
    Npm,
}

impl Kind {
    const fn label(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Npm => "npm",
        }
    }

    fn from_number(number: u8) -> Option<Self> {
        ecosystems()
            .find(|(value, _)| *value == number)
            .map(|(_, kind)| kind)
    }
}

fn ecosystems() -> impl Iterator<Item = (u8, Kind)> {
    (1u8..).zip(ECOSYSTEMS)
}

#[derive(Clone)]
struct Manifest {
    kind: Kind,
    path: PathBuf,
    directory: PathBuf,
    name: Option<String>,
    version: Option<String>,
    inherited: bool,
    workspace_root: bool,
}

struct Candidate {
    name: String,
    name_manifest: PathBuf,
    directory: PathBuf,
    cargo: Option<PathBuf>,
    npm: Option<PathBuf>,
    cargo_version: Option<String>,
    npm_version: Option<String>,
}

impl Candidate {
    fn primary_manifest(&self) -> &Path {
        self.cargo
            .as_deref()
            .or(self.npm.as_deref())
            .unwrap_or_else(|| Path::new(""))
    }

    const fn has_manifest(&self, kind: Kind) -> bool {
        match kind {
            Kind::Cargo => self.cargo.is_some(),
            Kind::Npm => self.npm.is_some(),
        }
    }
}

struct Scan {
    manifests: Vec<Manifest>,
    candidates: Vec<Candidate>,
    notes: Vec<String>,
    cargo_workspaces: HashSet<PathBuf>,
    npm_workspaces: HashSet<PathBuf>,
}

/// Writes the selected config sections, or prints them under `options.dry_run`.
///
/// # Errors
///
/// Returns [`Error::Config`] for an invalid write target, [`Error::Repository`]
/// for a refused or conflicting package, and [`Error::Environment`] when the
/// repository cannot be read or written.
pub fn run(options: &Options<'_>) -> Result<(), Error> {
    let sections = canonical(&options.sections);
    let target = resolve_target(options.cwd, options.config)?;
    if target.path.is_dir() {
        return Err(Error::Config(format!(
            "cannot write {}: it is a directory",
            target.label
        )));
    }
    let existing = read_existing(&target)?;
    let (packages, cargo_workspaces, npm_workspaces) = if sections.contains(&Section::Version) {
        let scan = scan(&target.root)?;
        print_detected(&scan.candidates);
        let interactive = io::stdin().is_terminal();
        if interactive && scan.candidates.is_empty() {
            eprintln!("No Cargo.toml or package.json found.");
            eprintln!();
        }
        for note in &scan.notes {
            eprintln!("{note}");
        }

        let detected = detected_kinds(&scan.candidates);
        let selection = if interactive {
            prompt(&detected)?
        } else {
            Some(detected.clone())
        };
        let Some(selection) = selection else {
            eprintln!("nothing written");
            return Ok(());
        };
        if !interactive && detected.is_empty() {
            eprintln!("No Cargo.toml or package.json found; nothing written.");
            return Ok(());
        }
        for kind in ECOSYSTEMS {
            if selection.contains(&kind) && !detected.contains(&kind) {
                let label = kind.label();
                eprintln!("no {label} manifests found; no {label} package written");
            }
        }

        let selected: Vec<Manifest> = scan
            .manifests
            .iter()
            .filter(|manifest| selection.contains(&manifest.kind))
            .cloned()
            .collect();
        let mut filtered_notes = Vec::new();
        let packages = group(&selected, &mut filtered_notes);
        for note in &filtered_notes {
            if !scan.notes.contains(note) {
                eprintln!("{note}");
            }
        }

        validate(&packages, &target.label)?;
        (packages, scan.cargo_workspaces, scan.npm_workspaces)
    } else {
        (Vec::new(), HashSet::new(), HashSet::new())
    };

    let text = fresh(
        &sections,
        &packages,
        &target.root,
        &cargo_workspaces,
        &npm_workspaces,
    );
    let Some(existing) = &existing else {
        validate_document(&target.label, &text)?;
        return finish(&target, &text, options.dry_run);
    };
    let differences = differences(&sections, existing, &text)?;
    let missing = sections
        .iter()
        .any(|section| !existing.table.contains_key(section.name()));
    if differences.is_empty() && !missing {
        if options.dry_run {
            print_document(&existing.text)?;
        } else {
            eprintln!("{} is up to date", target.label);
        }
        return Ok(());
    }
    if !differences.is_empty() && !options.dry_run && !options.force {
        return Err(Error::Repository(format!(
            "cannot write {}: selected sections differ; pass --force to replace them\n{}",
            target.label,
            differences.join("\n")
        )));
    }
    let merged = merge(&sections, existing, &text)?;
    validate_document(&target.label, &merged)?;
    finish(&target, &merged, options.dry_run)
}

fn finish(target: &Target, text: &str, dry_run: bool) -> Result<(), Error> {
    if dry_run {
        print_document(text)?;
        return Ok(());
    }
    write_atomic(&target.path, text)?;
    eprintln!("wrote {}", target.label);
    Ok(())
}

fn read_existing(target: &Target) -> Result<Option<ExistingConfig>, Error> {
    let text = match fs::read_to_string(&target.path) {
        Ok(text) => text,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(&target.path).is_ok() {
                return Err(Error::Environment(format!(
                    "failed to read `{}`: it is a link whose target does not exist",
                    target.path.display()
                )));
            }
            return Ok(None);
        }
        Err(source) if source.kind() == io::ErrorKind::InvalidData => {
            return Err(Error::Config(format!(
                "{}: the file is not valid UTF-8",
                target.label
            )));
        }
        Err(source) => {
            return Err(Error::Environment(format!(
                "failed to read `{}`: {source}",
                target.path.display()
            )));
        }
    };
    let table: toml::Table = toml::from_str(&text)
        .map_err(|error| Error::Config(format!("{}: {error}", target.label)))?;
    let config = crate::Config::from_toml(&text)
        .map_err(|error| Error::Config(format!("{}: {error}", target.label)))?;
    Ok(Some(ExistingConfig {
        text,
        table,
        config,
    }))
}

fn differences(
    sections: &[Section],
    existing: &ExistingConfig,
    generated: &str,
) -> Result<Vec<String>, Error> {
    let generated = crate::Config::from_toml(generated)
        .map_err(|error| Error::Config(format!("generated config: {error}")))?;
    let mut differences = Vec::new();
    for section in sections {
        if !existing.table.contains_key(section.name())
            || equal(*section, &existing.config, &generated)
        {
            continue;
        }
        differences.push(format!(
            "  {}: the existing section differs",
            section.name()
        ));
    }
    Ok(differences)
}

fn equal(section: Section, existing: &crate::Config, generated: &crate::Config) -> bool {
    match section {
        Section::Commit => existing.commit == generated.commit,
        Section::Changelog => existing.changelog == generated.changelog,
        Section::Version => existing.version == generated.version,
    }
}

fn merge(
    sections: &[Section],
    existing: &ExistingConfig,
    generated: &str,
) -> Result<String, Error> {
    let generated_config = crate::Config::from_toml(generated)
        .map_err(|error| Error::Config(format!("generated config: {error}")))?;
    let generated: DocumentMut = generated
        .parse::<DocumentMut>()
        .map_err(|error| Error::Config(format!("generated config: {error}")))?;
    let mut document = existing
        .text
        .parse::<DocumentMut>()
        .map_err(|error| Error::Config(error.to_string()))?;
    for section in sections {
        let name = section.name();
        let present = document.as_table().contains_key(name);
        if present && equal(*section, &existing.config, &generated_config) {
            continue;
        }
        let Some(source) = generated.as_table().get(name) else {
            return Err(Error::Config(format!(
                "generated config is missing [{name}]"
            )));
        };
        let mut item = source.clone();
        if present {
            let Some(old) = document.as_table().get(name) else {
                continue;
            };
            let existing_first = first_serialized_table(old, *section);
            let position = existing_first.and_then(Table::position).unwrap_or(1);
            if let Some(prefix) = existing_first.and_then(|table| table.decor().prefix().cloned())
                && let Some(table) = first_fragment_table_mut(&mut item, *section)
            {
                table.decor_mut().set_prefix(prefix);
            }
            set_positions(&mut item, position);
            if let Some(slot) = document.as_table_mut().get_mut(name) {
                *slot = item;
            }
        } else {
            let trailing = document.trailing().as_str().unwrap_or("").to_owned();
            document.set_trailing("");
            let rendered = document.to_string();
            let retained = trailing.trim_end_matches(['\n', '\r']);
            let prefix = if retained.trim().is_empty() {
                if rendered.is_empty() {
                    trailing
                } else {
                    "\n".to_owned()
                }
            } else {
                format!("{retained}\n\n")
            };
            if let Some(table) = first_fragment_table_mut(&mut item, *section) {
                table.decor_mut().set_prefix(prefix);
            }
            let position = max_position(&document).saturating_add(1);
            set_positions(&mut item, position);
            document.as_table_mut().insert(name, item);
        }
    }
    let mut text = document.to_string();
    while text.ends_with('\n') {
        text.pop();
    }
    text.push('\n');
    Ok(text)
}

/// Returns the table that serializes first: the explicit changelog table, else its first section.
fn first_serialized_table(item: &Item, section: Section) -> Option<&Table> {
    let table = item.as_table()?;
    if section != Section::Changelog || !table.is_implicit() {
        return Some(table);
    }
    table.get("sections")?.as_array_of_tables()?.get(0)
}

/// Returns a generated fragment's first table.
fn first_fragment_table_mut(item: &mut Item, section: Section) -> Option<&mut Table> {
    match section {
        Section::Commit | Section::Version => item.as_table_mut(),
        Section::Changelog => item
            .as_table_mut()?
            .get_mut("sections")?
            .as_array_of_tables_mut()?
            .get_mut(0),
    }
}

fn set_positions(item: &mut Item, position: isize) {
    match item {
        Item::Table(table) => set_table_positions(table, position),
        Item::ArrayOfTables(tables) => {
            for table in tables.iter_mut() {
                set_table_positions(table, position);
            }
        }
        _ => {}
    }
}

fn set_table_positions(table: &mut Table, position: isize) {
    table.set_position(Some(position));
    for (_, item) in table.iter_mut() {
        set_positions(item, position);
    }
}

fn max_position(document: &DocumentMut) -> isize {
    let mut max = 0;
    for (_, item) in document.as_table() {
        track_position(item, &mut max);
    }
    max
}

fn track_position(item: &Item, max: &mut isize) {
    match item {
        Item::Table(table) => {
            if let Some(position) = table.position() {
                *max = (*max).max(position);
            }
            for (_, item) in table {
                track_position(item, max);
            }
        }
        Item::ArrayOfTables(tables) => {
            for table in tables {
                if let Some(position) = table.position() {
                    *max = (*max).max(position);
                }
                for (_, item) in table {
                    track_position(item, max);
                }
            }
        }
        _ => {}
    }
}

fn validate_document(label: &str, text: &str) -> Result<(), Error> {
    crate::Config::from_toml(text)
        .map(|_| ())
        .map_err(|error| Error::Config(format!("{label}: {error}")))
}

fn print_document(text: &str) -> Result<(), Error> {
    print!("{text}");
    io::stdout()
        .flush()
        .map_err(|source| Error::Environment(format!("failed to write the config: {source}")))
}

fn canonical(sections: &[Section]) -> Vec<Section> {
    let mut sections = sections.to_vec();
    sections.sort_unstable();
    sections.dedup();
    sections
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), Error> {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory).map_err(|source| {
        Error::Environment(format!(
            "failed to create a temporary file next to `{}`: {source}",
            path.display()
        ))
    })?;
    temporary.write_all(contents.as_bytes()).map_err(|source| {
        Error::Environment(format!("failed to write `{}`: {source}", path.display()))
    })?;
    if let Ok(metadata) = fs::metadata(path) {
        fs::set_permissions(temporary.path(), metadata.permissions()).ok();
    }
    temporary.persist(path).map_err(|error| {
        Error::Environment(format!(
            "failed to replace `{}`: {}",
            path.display(),
            error.error
        ))
    })?;
    Ok(())
}

fn resolve_target(cwd: &Path, config: Option<&Path>) -> Result<Target, Error> {
    let worktree = worktree_root(cwd);
    let root = worktree.clone().unwrap_or_else(|| cwd.to_path_buf());
    if let Some(config) = config {
        let path = if config.is_absolute() {
            config.to_path_buf()
        } else {
            cwd.join(config)
        };
        let path = normalize_lexically(&path);
        let label = relative_label(&path, &root);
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
            let name = path.file_name().ok_or_else(|| {
                Error::Config(format!(
                    "cannot write {label}: it is outside the worktree {}",
                    worktree.display()
                ))
            })?;
            let canonical = fs::canonicalize(parent)
                .map_err(|source| {
                    Error::Environment(format!(
                        "failed to resolve `{}`: {source}",
                        parent.display()
                    ))
                })?
                .join(name);
            let canonical_root = fs::canonicalize(worktree).map_err(|source| {
                Error::Environment(format!(
                    "failed to resolve `{}`: {source}",
                    worktree.display()
                ))
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err(Error::Config(format!(
                    "cannot write {label}: it is outside the worktree {}",
                    worktree.display()
                )));
            }
        }
        return Ok(Target { path, label, root });
    }
    let path = discover_config(cwd).unwrap_or_else(|| root.join("conventions.toml"));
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
        let name = entry.file_name();
        if name != OsStr::new("Cargo.toml") && name != OsStr::new("package.json") {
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

    let mut cargo_workspaces = HashSet::new();
    let mut npm_workspaces = HashSet::new();
    let mut parsed = Vec::new();
    for manifest in manifests {
        scan_manifest(
            root,
            &manifest,
            &mut parsed,
            &mut cargo_workspaces,
            &mut npm_workspaces,
        )?;
    }

    let mut notes = Vec::new();
    let candidates = group(&parsed, &mut notes);
    Ok(Scan {
        manifests: parsed,
        candidates,
        notes,
        cargo_workspaces,
        npm_workspaces,
    })
}

fn scan_manifest(
    root: &Path,
    manifest: &Path,
    parsed: &mut Vec<Manifest>,
    cargo_workspaces: &mut HashSet<PathBuf>,
    npm_workspaces: &mut HashSet<PathBuf>,
) -> Result<(), Error> {
    let text = fs::read_to_string(root.join(manifest)).map_err(|source| {
        Error::Environment(format!("failed to read `{}`: {source}", manifest.display()))
    })?;
    let directory = manifest
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    if manifest.file_name() == Some(OsStr::new("package.json")) {
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
            Error::Repository(format!(
                "`{}` is not valid JSON: {error}",
                manifest.display()
            ))
        })?;
        let Some(table) = value.as_object() else {
            return Ok(());
        };
        let workspace_root = table.contains_key("workspaces");
        if workspace_root {
            npm_workspaces.insert(directory.clone());
        }
        parsed.push(Manifest {
            kind: Kind::Npm,
            path: manifest.to_path_buf(),
            directory,
            name: table
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            version: table
                .get("version")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            inherited: false,
            workspace_root,
        });
        return Ok(());
    }

    let table: toml::Table = toml::from_str(&text).map_err(|error| {
        Error::Repository(format!(
            "`{}` is not valid TOML: {error}",
            manifest.display()
        ))
    })?;
    if table.get("workspace").is_some_and(toml::Value::is_table) {
        cargo_workspaces.insert(directory.clone());
    }
    let Some(package) = table.get("package").and_then(toml::Value::as_table) else {
        return Ok(());
    };
    let (version, inherited) = match package.get("version") {
        Some(toml::Value::String(version)) => (Some(version.clone()), false),
        Some(toml::Value::Table(version))
            if version.get("workspace").and_then(toml::Value::as_bool) == Some(true) =>
        {
            (None, true)
        }
        _ => (None, false),
    };
    parsed.push(Manifest {
        kind: Kind::Cargo,
        path: manifest.to_path_buf(),
        directory,
        name: package
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        version,
        inherited,
        workspace_root: false,
    });
    Ok(())
}

fn group(manifests: &[Manifest], notes: &mut Vec<String>) -> Vec<Candidate> {
    let mut directories: BTreeMap<PathBuf, Vec<Manifest>> = BTreeMap::new();
    for manifest in manifests {
        directories
            .entry(manifest.directory.clone())
            .or_default()
            .push(manifest.clone());
    }

    let mut candidates = Vec::new();
    for (directory, group) in directories {
        let cargo = group.iter().find(|manifest| manifest.kind == Kind::Cargo);
        let npm = group.iter().find(|manifest| manifest.kind == Kind::Npm);
        let name_source = cargo
            .filter(|manifest| manifest.name.is_some())
            .or_else(|| npm.filter(|manifest| manifest.name.is_some()));
        let cargo_version = cargo.and_then(|manifest| manifest.version.clone());
        let npm_version = npm.and_then(|manifest| manifest.version.clone());
        let has_version = cargo_version.is_some() || npm_version.is_some();
        if name_source.is_none() || !has_version {
            for manifest in &group {
                push_skip_note(manifest, notes);
            }
            continue;
        }
        let Some(name) = name_source.and_then(|manifest| manifest.name.clone()) else {
            continue;
        };
        let name_manifest = name_source.map_or_else(PathBuf::new, |manifest| manifest.path.clone());
        candidates.push(Candidate {
            name,
            name_manifest,
            directory,
            cargo: cargo.map(|manifest| manifest.path.clone()),
            npm: npm.map(|manifest| manifest.path.clone()),
            cargo_version,
            npm_version,
        });
    }
    candidates
}

fn push_skip_note(manifest: &Manifest, notes: &mut Vec<String>) {
    let path = posix_path(&manifest.path);
    match manifest.kind {
        Kind::Cargo => {
            if manifest.name.is_none() {
                notes.push(format!("skipped {path}: no package.name"));
            } else if manifest.inherited {
                notes.push(format!(
                    "skipped {path}: version is inherited from the workspace; declare an explicit version"
                ));
            } else if manifest.version.is_none() {
                notes.push(format!("skipped {path}: no package.version"));
            }
        }
        Kind::Npm => {
            if manifest.workspace_root && manifest.version.is_none() {
                return;
            }
            if manifest.name.is_none() {
                notes.push(format!("skipped {path}: no name"));
            } else if manifest.version.is_none() {
                notes.push(format!("skipped {path}: no version"));
            }
        }
    }
}

fn print_detected(candidates: &[Candidate]) {
    if candidates.is_empty() {
        return;
    }
    eprintln!("Detected manifests:");
    for candidate in candidates {
        if let Some(cargo) = &candidate.cargo {
            eprintln!("  {:<6} {}", Kind::Cargo.label(), posix_path(cargo));
        }
        if let Some(npm) = &candidate.npm {
            eprintln!("  {:<6} {}", Kind::Npm.label(), posix_path(npm));
        }
    }
    eprintln!();
}

fn detected_kinds(candidates: &[Candidate]) -> Vec<Kind> {
    ECOSYSTEMS
        .into_iter()
        .filter(|kind| {
            candidates
                .iter()
                .any(|candidate| candidate.has_manifest(*kind))
        })
        .collect()
}

fn prompt(detected: &[Kind]) -> Result<Option<Vec<Kind>>, Error> {
    let label = if detected.is_empty() {
        "none".to_owned()
    } else {
        ecosystems()
            .filter(|(_, kind)| detected.contains(kind))
            .map(|(number, _)| number.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    eprintln!("Ecosystems [{label}]:");
    for (number, kind) in ecosystems() {
        if detected.contains(&kind) {
            eprintln!("  {number}. {:<6} (detected)", kind.label());
        } else {
            eprintln!("  {number}. {}", kind.label());
        }
    }
    eprint!("> ");
    io::stderr()
        .flush()
        .map_err(|source| Error::Environment(format!("failed to write the prompt: {source}")))?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|source| Error::Environment(format!("failed to read the selection: {source}")))?;
    parse_selection(&line, detected)
}

fn parse_selection(input: &str, detected: &[Kind]) -> Result<Option<Vec<Kind>>, Error> {
    let input = input.trim();
    if input == "q" {
        return Ok(None);
    }
    if input.is_empty() {
        return Ok(if detected.is_empty() {
            None
        } else {
            Some(detected.to_vec())
        });
    }
    let mut requested = Vec::new();
    for part in input.split(',') {
        let number = part
            .trim()
            .parse::<u8>()
            .map_err(|_| invalid_selection(input))?;
        requested.push(Kind::from_number(number).ok_or_else(|| invalid_selection(input))?);
    }
    Ok(Some(
        ECOSYSTEMS
            .into_iter()
            .filter(|kind| requested.contains(kind))
            .collect(),
    ))
}

fn invalid_selection(input: &str) -> Error {
    Error::Config(format!(
        "invalid selection `{input}`; expected comma-separated numbers or `q`"
    ))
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
                    posix_path(&candidate.name_manifest)
                ),
            ));
        }
        if let (Some(cargo), Some(npm)) = (&candidate.cargo_version, &candidate.npm_version)
            && cargo != npm
        {
            let cargo_manifest = candidate.cargo.as_deref().unwrap_or_else(|| Path::new(""));
            let npm_manifest = candidate.npm.as_deref().unwrap_or_else(|| Path::new(""));
            return Err(grouping_error(
                target,
                &format!(
                    "`{}` and `{}` declare different versions ({cargo} and {npm}); align them or configure manually",
                    posix_path(cargo_manifest),
                    posix_path(npm_manifest)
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
                    posix_path(&previous.name_manifest),
                    posix_path(&candidate.name_manifest)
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
                    posix_path(child.primary_manifest()),
                    posix_path(parent.primary_manifest())
                ),
            ));
        }
    }
    Ok(())
}

fn grouping_error(target: &str, message: &str) -> Error {
    Error::Repository(format!("cannot write {target}: {message}"))
}

fn workspace_lockfile(
    directory: &Path,
    root: &Path,
    workspaces: &HashSet<PathBuf>,
    name: &str,
) -> Option<(String, bool)> {
    let workspace = directory
        .ancestors()
        .find(|ancestor| workspaces.contains(*ancestor))
        .unwrap_or(directory);
    let path = workspace.join(name);
    if !root.join(&path).is_file() {
        return None;
    }
    Some((posix_path(&path), workspace == directory))
}

fn cargo_lockfile(
    candidate: &Candidate,
    root: &Path,
    workspaces: &HashSet<PathBuf>,
) -> Option<String> {
    candidate.cargo_version.as_ref()?;
    workspace_lockfile(&candidate.directory, root, workspaces, "Cargo.lock").map(|(path, _)| path)
}

fn npm_lockfile(
    candidate: &Candidate,
    root: &Path,
    workspaces: &HashSet<PathBuf>,
) -> Option<(String, bool)> {
    candidate.npm_version.as_ref()?;
    workspace_lockfile(&candidate.directory, root, workspaces, "package-lock.json")
}

const HEADER: &str = "# conventions.toml, generated by the fsconventions suite.";

fn fresh(
    sections: &[Section],
    candidates: &[Candidate],
    root: &Path,
    cargo_workspaces: &HashSet<PathBuf>,
    npm_workspaces: &HashSet<PathBuf>,
) -> String {
    let fragments: Vec<String> = canonical(sections)
        .iter()
        .map(|section| render(*section, candidates, root, cargo_workspaces, npm_workspaces))
        .collect();
    let mut text = String::from(HEADER);
    text.push('\n');
    if !fragments.is_empty() {
        text.push('\n');
        text.push_str(&fragments.join("\n"));
    }
    text
}

fn render(
    section: Section,
    candidates: &[Candidate],
    root: &Path,
    cargo_workspaces: &HashSet<PathBuf>,
    npm_workspaces: &HashSet<PathBuf>,
) -> String {
    match section {
        Section::Commit => render_commit(),
        Section::Changelog => render_changelog(),
        Section::Version => render_version(candidates, root, cargo_workspaces, npm_workspaces),
    }
}

fn render_commit() -> String {
    let mut text = String::from("[commit]\ntypes = ");
    push_array(&mut text, &crate::config::DEFAULT_TYPES);
    text.push_str("scopes = []\n");
    text.push_str("header-length = 100\n");
    text.push_str("body-line-length = 100\n");
    text.push_str("footer-line-length = 100\n");
    text.push_str("allow-empty-scope = false\n");
    text.push_str("ignore-merge-commits = true\n");
    text.push_str("ignore-fixup-squash = true\n");
    text
}

fn render_changelog() -> String {
    let mut text = String::new();
    for (index, (title, types)) in crate::config::DEFAULT_SECTIONS.iter().enumerate() {
        if index != 0 {
            text.push('\n');
        }
        push_section(&mut text, title, types);
    }
    text
}

fn render_version(
    candidates: &[Candidate],
    root: &Path,
    cargo_workspaces: &HashSet<PathBuf>,
    npm_workspaces: &HashSet<PathBuf>,
) -> String {
    let mut text = String::from("[version]\ntag-template = ");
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
        text.push('\n');
        if let Some(cargo) = &candidate.cargo
            && candidate.cargo_version.is_some()
        {
            push_target(&mut text, cargo, "toml", "package.version");
        }
        if let Some(npm) = &candidate.npm
            && candidate.npm_version.is_some()
        {
            push_target(&mut text, npm, "json", "version");
        }
        if let Some(lockfile) = cargo_lockfile(candidate, root, cargo_workspaces) {
            text.push_str("\n[[version.packages.lockfiles]]\npath = ");
            text.push_str(&toml_string(&lockfile));
            text.push_str(
                "\nformat = \"toml\"\nkey = \"package.*.version\"\nwhere = { name = \"{package}\" }\nabsent = [\"source\"]\n",
            );
        }
        if let Some((lockfile, is_lockfile_root)) = npm_lockfile(candidate, root, npm_workspaces) {
            if is_lockfile_root {
                push_npm_lockfile(&mut text, &lockfile, "version");
            }
            push_npm_lockfile(&mut text, &lockfile, "packages[\"{path}\"].version");
        }
        if let Some(cargo) = &candidate.cargo {
            push_cargo_dependents(&mut text, cargo);
        } else if let Some(npm) = &candidate.npm {
            push_npm_dependents(&mut text, npm);
        }
    }
    text
}

fn push_target(text: &mut String, path: &Path, format: &str, key: &str) {
    text.push_str("\n[[version.packages.files]]\npath = ");
    text.push_str(&toml_string(&posix_path(path)));
    text.push_str("\nformat = \"");
    text.push_str(format);
    text.push_str("\"\nkey = ");
    text.push_str(&toml_string(key));
    text.push('\n');
}

fn push_npm_lockfile(text: &mut String, lockfile: &str, key: &str) {
    text.push_str("\n[[version.packages.lockfiles]]\npath = ");
    text.push_str(&toml_string(lockfile));
    text.push_str("\nformat = \"json\"\nkey = ");
    text.push_str(&toml_string(key));
    text.push('\n');
}

fn push_cargo_dependents(text: &mut String, manifest: &Path) {
    text.push_str("\n[version.packages.dependents]\nmanifest = ");
    text.push_str(&toml_string(&posix_path(manifest)));
    text.push_str("\nname-key = \"package.name\"\ntables = ");
    push_array(text, &CARGO_DEPENDENCY_TABLES);
    text.push_str("requirement = \"cargo\"\n");
    text.push_str("rename-key = \"package\"\n");
    text.push_str("workspace = { table = \"workspace.dependencies\", marker = \"workspace\" }\n");
}

fn push_npm_dependents(text: &mut String, manifest: &Path) {
    text.push_str("\n[version.packages.dependents]\nmanifest = ");
    text.push_str(&toml_string(&posix_path(manifest)));
    text.push_str("\nname-key = \"name\"\ntables = [");
    for (index, table) in NPM_DEPENDENCY_TABLES.iter().enumerate() {
        if index != 0 {
            text.push_str(", ");
        }
        text.push_str(&toml_string(table));
    }
    text.push_str("]\nrequirement = \"npm\"\n");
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
    text.push_str("[[changelog.sections]]\ntitle = ");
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
    toml_edit::Value::from(value).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(section: Section) -> String {
        render(
            section,
            &[],
            Path::new(""),
            &HashSet::new(),
            &HashSet::new(),
        )
    }

    #[test]
    fn an_empty_package_list_still_writes_a_parsable_config() {
        let text = fresh(
            &[Section::Commit, Section::Changelog, Section::Version],
            &[],
            Path::new(""),
            &HashSet::new(),
            &HashSet::new(),
        );
        let config = crate::Config::from_toml(&text).unwrap();
        assert_eq!(config.version.tag_template, "v{version}");
        assert_eq!(config.version.packages.len(), 0);
    }

    #[test]
    fn a_fragment_starts_at_its_table_header_and_ends_with_one_newline() {
        for (section, header) in [
            (Section::Commit, "[commit]\n"),
            (Section::Changelog, "[[changelog.sections]]\n"),
            (Section::Version, "[version]\n"),
        ] {
            let text = rendered(section);
            assert!(text.starts_with(header), "{section:?}: {text}");
            assert!(text.ends_with('\n'), "{section:?}: {text}");
            assert!(!text.ends_with("\n\n"), "{section:?}: {text}");
            assert!(!text.contains('\r'), "{section:?}: {text}");
            crate::Config::from_toml(&text).unwrap();
        }
    }

    #[test]
    fn a_commit_fragment_parses_as_the_default_commit_config() {
        let text = rendered(Section::Commit);
        let parsed = crate::Config::from_toml(&text).unwrap();
        assert_eq!(parsed.commit, crate::CommitConfig::default());
        assert_eq!(
            parsed.commit.types,
            [
                "build", "chore", "docs", "feat", "fix", "ops", "perf", "refactor", "revert",
                "style", "test",
            ]
        );
        assert_eq!(parsed.commit.scopes, Vec::<String>::new());
        assert_eq!(parsed.commit.header_length, 100);
        assert_eq!(parsed.commit.body_line_length, 100);
        assert_eq!(parsed.commit.footer_line_length, 100);
        assert!(!parsed.commit.allow_empty_scope);
        assert!(parsed.commit.ignore_merge_commits);
        assert!(parsed.commit.ignore_fixup_squash);
    }

    #[test]
    fn a_changelog_fragment_renders_the_six_default_sections() {
        let text = rendered(Section::Changelog);
        assert!(!text.contains("[changelog]\n"), "{text}");
        let parsed = crate::Config::from_toml(&text).unwrap();
        let expected: [(&str, &[&str]); 6] = [
            ("Added", &["feat"]),
            ("Changed", &["perf", "refactor"]),
            ("Deprecated", &[]),
            ("Removed", &[]),
            ("Fixed", &["fix"]),
            ("Security", &[]),
        ];
        assert_eq!(parsed.changelog.sections.len(), expected.len());
        for (section, (title, types)) in parsed.changelog.sections.iter().zip(expected) {
            assert_eq!(section.title, title);
            let actual: Vec<&str> = section.types.iter().map(String::as_str).collect();
            assert_eq!(actual.as_slice(), types);
        }
    }

    #[test]
    fn a_version_fragment_omits_empty_collections_and_orders_its_policy() {
        let text = rendered(Section::Version);
        let mut offset = 0;
        for line in [
            "tag-template = \"v{version}\"",
            "first-version = \"0.1.0\"",
            "breaking-pre-1 = \"minor\"",
            "write-version = true",
            "tag = true",
            "commit = true",
        ] {
            let position = text.find(line).unwrap();
            assert!(position >= offset, "{line} is out of order: {text}");
            offset = position;
        }
        assert!(!text.contains("type-bumps"));
        assert!(!text.contains("[[version.packages]]"));
        let parsed = crate::Config::from_toml(&text).unwrap();
        assert_eq!(parsed.version.packages, Vec::new());
        assert_eq!(parsed.version.tag_template, "v{version}");
    }

    #[test]
    fn a_fresh_document_joins_the_header_and_sorted_sections() {
        let text = fresh(
            &[Section::Version, Section::Changelog, Section::Commit],
            &[],
            Path::new(""),
            &HashSet::new(),
            &HashSet::new(),
        );
        assert!(
            text.starts_with(
                "# conventions.toml, generated by the fsconventions suite.\n\n[commit]\n"
            ),
            "{text}"
        );
        assert!(text.contains("\n\n[[changelog.sections]]\n"), "{text}");
        assert!(text.contains("\n\n[version]\n"), "{text}");
        assert!(!text.contains("\n\n\n"), "{text}");
        assert!(!text.contains('\r'), "{text}");
        assert!(text.ends_with('\n'), "{text}");
        assert!(!text.ends_with("\n\n"), "{text}");
        crate::Config::from_toml(&text).unwrap();
    }

    #[test]
    fn an_empty_selection_writes_only_the_header() {
        let text = fresh(&[], &[], Path::new(""), &HashSet::new(), &HashSet::new());
        assert_eq!(text, format!("{HEADER}\n"));
    }

    #[test]
    fn an_absent_tag_template_matches_the_zero_package_template() {
        let text = "[version]\nfirst-version = \"0.1.0\"\n";
        let table: toml::Table = toml::from_str(text).unwrap();
        let config = crate::Config::from_toml(text).unwrap();
        let existing = ExistingConfig {
            text: text.to_owned(),
            table,
            config,
        };
        let generated = rendered(Section::Version);
        assert_eq!(
            differences(&[Section::Version], &existing, &generated).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_empty_selection_accepts_the_detected_set() {
        assert_eq!(
            parse_selection("\n", &[Kind::Cargo, Kind::Npm])
                .ok()
                .flatten(),
            Some(vec![Kind::Cargo, Kind::Npm])
        );
    }

    #[test]
    fn a_comma_separated_selection_narrows_the_set() {
        assert_eq!(
            parse_selection("2\n", &[Kind::Cargo, Kind::Npm])
                .ok()
                .flatten(),
            Some(vec![Kind::Npm])
        );
        assert_eq!(
            parse_selection("2, 1", &[]).ok().flatten(),
            Some(vec![Kind::Cargo, Kind::Npm])
        );
    }

    #[test]
    fn q_and_an_empty_selection_with_nothing_detected_abort() {
        assert!(parse_selection("q\n", &[Kind::Cargo]).unwrap().is_none());
        assert!(parse_selection("", &[]).unwrap().is_none());
    }

    #[test]
    fn an_unknown_selection_is_an_error() {
        let error = parse_selection("3", &[Kind::Cargo]).unwrap_err();
        assert_eq!(error.code(), 2);
        assert_eq!(
            error.to_string(),
            "invalid selection `3`; expected comma-separated numbers or `q`"
        );
    }
}
