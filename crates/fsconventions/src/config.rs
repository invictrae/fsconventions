//! The optional `conventions.toml`: strict parse, defaults, and discovery.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

use semver::{BuildMetadata, Prerelease, Version};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Error;

/// The eleven default commit types.
pub const DEFAULT_TYPES: [&str; 11] = [
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];

const TOP_LEVEL_KEYS: [&str; 3] = ["commit", "changelog", "version"];
const COMMIT_KEYS: [&str; 8] = [
    "types",
    "scopes",
    "header-length",
    "body-line-length",
    "footer-line-length",
    "allow-empty-scope",
    "ignore-merge-commits",
    "ignore-fixup-squash",
];
const CHANGELOG_KEYS: [&str; 1] = ["sections"];
const SECTION_KEYS: [&str; 2] = ["title", "types"];
const VERSION_KEYS: [&str; 8] = [
    "tag-template",
    "first-version",
    "breaking-pre-1",
    "write-version",
    "tag",
    "commit",
    "type-bumps",
    "packages",
];
const PACKAGE_KEYS: [&str; 9] = [
    "name",
    "path",
    "manifest",
    "changelog",
    "include",
    "exclude",
    "files",
    "lockfiles",
    "dependents",
];
const TARGET_KEYS: [&str; 4] = ["path", "format", "key", "regex"];
const LOCKFILE_KEYS: [&str; 5] = ["path", "format", "key", "where", "absent"];
const DEPENDENT_KEYS: [&str; 6] = [
    "manifest",
    "name-key",
    "tables",
    "requirement",
    "rename-key",
    "workspace",
];
const WORKSPACE_KEYS: [&str; 2] = ["table", "marker"];

/// House-style rules for `fscommit`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct CommitConfig {
    /// Accepted commit types.
    pub types: Vec<String>,
    /// Allowed scopes; empty means any non-empty scope.
    pub scopes: Vec<String>,
    /// Maximum header length in bytes.
    pub header_length: usize,
    /// Maximum body line length in bytes.
    pub body_line_length: usize,
    /// Maximum footer line length in bytes.
    pub footer_line_length: usize,
    /// Whether `feat(): x` is accepted.
    pub allow_empty_scope: bool,
    /// Whether merge commits are skipped by the linter.
    pub ignore_merge_commits: bool,
    /// Whether `fixup!`, `squash!` and `amend!` messages are skipped by the linter.
    pub ignore_fixup_squash: bool,
}

impl Default for CommitConfig {
    fn default() -> Self {
        Self {
            types: DEFAULT_TYPES
                .iter()
                .map(|kind| (*kind).to_owned())
                .collect(),
            scopes: Vec::new(),
            header_length: 100,
            body_line_length: 100,
            footer_line_length: 100,
            allow_empty_scope: false,
            ignore_merge_commits: true,
            ignore_fixup_squash: true,
        }
    }
}

/// Changelog configuration, where `sections` replaces the defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct ChangelogConfig {
    /// Declared sections in render order.
    pub sections: Vec<ChangelogSection>,
}

/// One changelog section and the commit types it collects.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ChangelogSection {
    /// Section heading.
    pub title: String,
    /// Commit types rendered into this section.
    pub types: Vec<String>,
}

/// Release configuration shared by `fschangelog` and `fsversion`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct VersionConfig {
    /// Tag template with `{package}` and `{version}` placeholders.
    pub tag_template: String,
    /// Version emitted by a first release.
    pub first_version: Version,
    /// How a breaking change bumps a `0.y.z` version.
    pub breaking_pre_1: BreakingPre1,
    /// Whether the version step writes manifests, targets and lockfiles.
    pub write_version: bool,
    /// Whether the release tag is created.
    pub tag: bool,
    /// Whether the release commit is created.
    pub commit: bool,
    /// Per-type bump levels; breaking changes always win.
    pub type_bumps: BTreeMap<String, TypeBump>,
    /// Declared packages, in config order.
    pub packages: Vec<Package>,
}

impl Default for VersionConfig {
    fn default() -> Self {
        Self {
            tag_template: "v{version}".to_owned(),
            first_version: Version::new(0, 1, 0),
            breaking_pre_1: BreakingPre1::Minor,
            write_version: true,
            tag: true,
            commit: true,
            type_bumps: BTreeMap::new(),
            packages: Vec::new(),
        }
    }
}

/// The pre-1.0 breaking bump choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BreakingPre1 {
    /// Bump `0.y.z` to `0.(y+1).0`.
    #[default]
    Minor,
    /// Bump `0.y.z` to `1.0.0`.
    Major,
}

/// A configured bump level for one commit type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypeBump {
    /// A minor bump.
    Minor,
    /// A patch bump.
    Patch,
    /// No bump.
    None,
}

/// One independently versioned package.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Package {
    /// Unique package name.
    pub name: String,
    /// Repository-root-relative package directory.
    pub path: PathBuf,
    /// Manifest location; inferred when absent.
    #[serde(default)]
    pub manifest: Manifest,
    /// Changelog path; inferred when absent.
    #[serde(default)]
    pub changelog: Option<PathBuf>,
    /// POSIX globs that include files in the package.
    #[serde(default)]
    pub include: Vec<String>,
    /// POSIX globs that exclude files from the package.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Version targets in declaration order.
    #[serde(default)]
    pub files: Vec<Target>,
    /// Lockfile rules, in declaration order.
    #[serde(default)]
    pub lockfiles: Vec<LockfileRule>,
    /// How the manifest is read for the dependents scan.
    #[serde(default)]
    pub dependents: Option<Dependents>,
}

/// One declarative rule for rewriting a package's entry in a lockfile.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct LockfileRule {
    /// Repository-root-relative lockfile path.
    pub path: PathBuf,
    /// How the lockfile is parsed.
    pub format: TargetFormat,
    /// Dotted key of the field to set.
    pub key: String,
    /// Field values the selected object must hold.
    #[serde(default)]
    pub r#where: BTreeMap<String, String>,
    /// Field names the selected object must not have.
    #[serde(default)]
    pub absent: Vec<String>,
}

/// How a package's manifest is read for the dependents scan.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Dependents {
    /// Repository-root-relative manifest path.
    pub manifest: PathBuf,
    /// Dotted key of the package's name in the manifest.
    pub name_key: String,
    /// Dotted table paths whose entries are dependencies.
    #[serde(default)]
    pub tables: Vec<String>,
    /// Requirement syntax; required when `tables` is not empty.
    #[serde(default)]
    pub requirement: Option<Requirement>,
    /// Dotted key of a dependency entry's rename field.
    #[serde(default)]
    pub rename_key: Option<String>,
    /// Workspace inheritance lookup.
    #[serde(default)]
    pub workspace: Option<Workspace>,
}

/// The requirement syntax a dependents section reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Requirement {
    /// Cargo's `VersionReq`.
    Cargo,
    /// npm's range syntax.
    Npm,
}

/// Where a dependency requirement is inherited from.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Workspace {
    /// Dotted table path in the workspace root manifest.
    pub table: String,
    /// Field set to `true` when the requirement is inherited.
    pub marker: String,
}

/// Where a package's authoritative `Cargo.toml` or `package.json` lives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Manifest {
    /// Infer `Cargo.toml`, then `package.json`.
    #[default]
    Auto,
    /// The package has no manifest and releases from tags alone.
    Disabled,
    /// An explicit manifest path.
    Path(PathBuf),
}

impl<'de> Deserialize<'de> for Manifest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(if value == "none" {
            Self::Disabled
        } else {
            Self::Path(PathBuf::from(value))
        })
    }
}

/// One extra file that carries the package version.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Target {
    /// Repository-root-relative file path.
    pub path: PathBuf,
    /// How the version is located and rewritten.
    pub format: TargetFormat,
    /// Dotted key for TOML and JSON targets.
    #[serde(default)]
    pub key: Option<String>,
    /// Regex with exactly one capture group for regex targets.
    #[serde(default)]
    pub regex: Option<String>,
}

/// One segment of a dotted config key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySegment {
    /// A literal name, written bare or as a quoted string.
    Name(String),
    /// `*`, matching exactly one entry.
    Wildcard,
}

/// A dotted key: bare names, quoted names, and wildcards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    text: String,
    segments: Vec<KeySegment>,
}

impl Key {
    /// Parses a key, returning `None` when a segment is malformed.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut segments = Vec::new();
        let mut rest = text;
        loop {
            let (after, segment, bare) = key_element(rest)?;
            segments.push(segment);
            let after = if bare {
                match after.strip_prefix("[\"") {
                    Some(quoted) => {
                        let (after, name) = quoted_segment(quoted)?;
                        segments.push(KeySegment::Name(name));
                        after
                    }
                    None => after,
                }
            } else {
                after
            };
            if after.is_empty() {
                return Some(Self {
                    text: text.to_owned(),
                    segments,
                });
            }
            rest = after.strip_prefix('.')?;
        }
    }

    /// Returns the key as it was written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Returns the parsed segments in order.
    #[must_use]
    pub fn segments(&self) -> &[KeySegment] {
        &self.segments
    }

    /// Returns whether any segment is a wildcard.
    #[must_use]
    pub fn has_wildcard(&self) -> bool {
        self.segments
            .iter()
            .any(|segment| matches!(segment, KeySegment::Wildcard))
    }
}

fn key_element(text: &str) -> Option<(&str, KeySegment, bool)> {
    if let Some(after) = text.strip_prefix('*') {
        return Some((after, KeySegment::Wildcard, false));
    }
    if let Some(after) = text.strip_prefix("[\"") {
        let (after, name) = quoted_segment(after)?;
        return Some((after, KeySegment::Name(name), false));
    }
    let length = text
        .find(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        })
        .unwrap_or(text.len());
    if length == 0 {
        return None;
    }
    let (bare, after) = text.split_at(length);
    Some((after, KeySegment::Name(bare.to_owned()), true))
}

fn quoted_segment(text: &str) -> Option<(&str, String)> {
    let mut name = String::new();
    let mut characters = text.char_indices();
    while let Some((index, character)) = characters.next() {
        match character {
            '\\' => match characters.next() {
                Some((_, '"')) => name.push('"'),
                Some((_, '\\')) => name.push('\\'),
                _ => return None,
            },
            '"' => {
                let (_, after) = text.split_at(index);
                let after = after.strip_prefix('"')?.strip_prefix(']')?;
                return Some((after, name));
            }
            _ => name.push(character),
        }
    }
    None
}

/// The supported version-target formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetFormat {
    /// A TOML document addressed by a dotted key.
    Toml,
    /// A JSON document addressed by a dotted key.
    Json,
    /// A regular expression with one capture group.
    Regex,
}

/// The whole `conventions.toml`, with defaults applied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// Linter rules.
    pub commit: CommitConfig,
    /// Changelog sections.
    pub changelog: ChangelogConfig,
    /// Release policy.
    pub version: VersionConfig,
}

/// A loaded config and the repository root its paths resolve against.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// Parsed configuration.
    pub config: Config,
    /// Repository root: the git toplevel, or the config file's directory.
    pub root: PathBuf,
    /// The file that was read, when one exists.
    pub path: Option<PathBuf>,
}

/// A package with its directory resolved against the repository root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPackage {
    /// Unique package name.
    pub name: String,
    /// Repository-root-relative directory; empty for the repository root.
    pub path: PathBuf,
    /// Package directory, resolved against the repository root.
    pub directory: PathBuf,
    /// Where the authoritative manifest lives.
    pub manifest: Manifest,
    /// Configured changelog path, repository-root-relative.
    pub changelog: Option<PathBuf>,
    /// Version targets in declaration order.
    pub files: Vec<Target>,
    /// Lockfile rules in declaration order.
    pub lockfiles: Vec<LockfileRule>,
    /// How the manifest is read for the dependents scan.
    pub dependents: Option<Dependents>,
}

impl LoadedConfig {
    /// Returns the declared packages, or the single root package when none are declared.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] naming the path when a declared package directory
    /// is missing.
    pub fn packages(&self) -> Result<Vec<ResolvedPackage>, Error> {
        if self.config.version.packages.is_empty() {
            return Ok(vec![ResolvedPackage {
                name: self
                    .root
                    .file_name()
                    .and_then(OsStr::to_str)
                    .unwrap_or("package")
                    .to_owned(),
                path: PathBuf::new(),
                directory: self.root.clone(),
                manifest: Manifest::Auto,
                changelog: None,
                files: Vec::new(),
                lockfiles: Vec::new(),
                dependents: None,
            }]);
        }
        self.config
            .version
            .packages
            .iter()
            .enumerate()
            .map(|(index, package)| {
                let directory = self.root.join(&package.path);
                if !directory.is_dir() {
                    let problem = if directory.exists() {
                        "is not a directory"
                    } else {
                        "does not exist"
                    };
                    return Err(config_error(format!(
                        "version.packages[{index}].path: `{}` {problem}",
                        package.path.display()
                    )));
                }
                Ok(ResolvedPackage {
                    name: package.name.clone(),
                    path: package.path.clone(),
                    directory,
                    manifest: package.manifest.clone(),
                    changelog: package.changelog.clone(),
                    files: package.files.clone(),
                    lockfiles: package.lockfiles.clone(),
                    dependents: package.dependents.clone(),
                })
            })
            .collect()
    }
}

impl Config {
    /// Parses and validates TOML text.
    ///
    /// Missing fields take their defaults.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] for TOML syntax errors, unknown sections or
    /// keys, wrong field types, and invalid commit types, scopes or lengths.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let table: toml::Table = toml::from_str(text).map_err(|error| Error::Config {
            message: error.to_string(),
        })?;

        for key in table.keys() {
            if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
                return Err(unknown_section(key));
            }
        }
        if let Some(commit_table) = table_table(&table, "commit")? {
            reject_unknown(commit_table, &COMMIT_KEYS, "commit")?;
        }
        if let Some(changelog_table) = table_table(&table, "changelog")? {
            reject_unknown(changelog_table, &CHANGELOG_KEYS, "changelog")?;
            check_sections(changelog_table)?;
        }
        let version_table = table_table(&table, "version")?;
        if let Some(version_table) = version_table {
            reject_unknown(version_table, &VERSION_KEYS, "version")?;
            check_packages(version_table)?;
        }

        let mut config = Self {
            commit: section(&table, "commit")?,
            changelog: section(&table, "changelog")?,
            version: section(&table, "version")?,
        };
        if !version_table.is_some_and(|table| table.contains_key("tag-template"))
            && config.version.packages.len() > 1
        {
            "{package}-v{version}".clone_into(&mut config.version.tag_template);
        }
        if config.version.first_version.pre != Prerelease::EMPTY {
            return Err(config_error(
                "version.first-version: must not be a prerelease".to_owned(),
            ));
        }
        config.version.first_version.build = BuildMetadata::EMPTY;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), Error> {
        let mut seen = HashSet::new();
        for (index, kind) in self.commit.types.iter().enumerate() {
            if kind.is_empty() || !kind.chars().all(|character| character.is_ascii_lowercase()) {
                return Err(config_error(format!(
                    "commit.types[{index}]: `{kind}` must be one or more lowercase ASCII letters"
                )));
            }
            if !seen.insert(kind) {
                return Err(config_error(format!(
                    "commit.types[{index}]: `{kind}` is duplicated"
                )));
            }
        }
        for (index, scope) in self.commit.scopes.iter().enumerate() {
            if scope.is_empty()
                || scope
                    .chars()
                    .any(|character| character.is_whitespace() || matches!(character, '(' | ')'))
            {
                return Err(config_error(format!(
                    "commit.scopes[{index}]: `{scope}` must be a non-empty token without whitespace or parentheses"
                )));
            }
        }
        for (key, length) in [
            ("header-length", self.commit.header_length),
            ("body-line-length", self.commit.body_line_length),
            ("footer-line-length", self.commit.footer_line_length),
        ] {
            if length == 0 {
                return Err(config_error(format!("commit.{key}: must be at least 1")));
            }
        }
        crate::tag::validate(&self.version.tag_template, self.version.packages.len() > 1)?;
        for kind in self.version.type_bumps.keys() {
            if kind == "revert" {
                return Err(config_error(
                    "version.type-bumps.revert: reverts toggle their target and are never configurable"
                        .to_owned(),
                ));
            }
            if !self.commit.types.iter().any(|accepted| accepted == kind) {
                return Err(config_error(format!(
                    "version.type-bumps.{kind}: `{kind}` is not one of commit.types"
                )));
            }
        }
        self.validate_sections()?;
        self.validate_packages()
    }

    fn validate_packages(&self) -> Result<(), Error> {
        let mut names = HashSet::new();
        let mut paths: Vec<(usize, &Path)> = Vec::new();
        let mut keys: HashMap<(PathBuf, String), (usize, usize)> = HashMap::new();
        let mut patterns: HashMap<(PathBuf, String), (usize, usize)> = HashMap::new();
        for (index, package) in self.version.packages.iter().enumerate() {
            let mut characters = package.name.chars();
            let valid_name = characters
                .next()
                .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
                && characters.all(|character| {
                    character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || matches!(character, '.' | '_' | '-')
                });
            if !valid_name {
                return Err(config_error(format!(
                    "version.packages[{index}].name: `{}` must match `^[a-z0-9][a-z0-9._-]*$`",
                    package.name
                )));
            }
            if !names.insert(package.name.as_str()) {
                return Err(config_error(format!(
                    "version.packages[{index}].name: `{}` is duplicated",
                    package.name
                )));
            }
            let label = format!("version.packages[{index}].path");
            check_relative(&package.path, &label)?;
            if let Manifest::Path(manifest) = &package.manifest {
                let manifest_label = format!("version.packages[{index}].manifest");
                check_relative(manifest, &manifest_label)?;
                let name = manifest.file_name().and_then(OsStr::to_str);
                if !matches!(name, Some("Cargo.toml" | "package.json")) {
                    return Err(config_error(format!(
                        "{manifest_label}: `{}` must be `Cargo.toml` or `package.json`, or `none`",
                        manifest.display()
                    )));
                }
            }
            if let Some(changelog) = &package.changelog {
                check_relative(changelog, &format!("version.packages[{index}].changelog"))?;
            }
            for (file_index, file) in package.files.iter().enumerate() {
                validate_target(index, file_index, file, package, &mut keys, &mut patterns)?;
            }
            for (previous_index, previous) in &paths {
                if *previous == package.path.as_path() {
                    return Err(config_error(format!(
                        "{label}: `{}` duplicates version.packages[{previous_index}].path",
                        package.path.display()
                    )));
                }
                if previous.starts_with(&package.path) {
                    return Err(config_error(format!(
                        "{label}: `{}` is nested inside `{}`",
                        previous.display(),
                        package.path.display()
                    )));
                }
                if package.path.starts_with(previous) {
                    return Err(config_error(format!(
                        "{label}: `{}` is nested inside `{}`",
                        package.path.display(),
                        previous.display()
                    )));
                }
            }
            paths.push((index, package.path.as_path()));
        }
        Ok(())
    }

    fn validate_sections(&self) -> Result<(), Error> {
        let mut mapped: HashMap<&str, usize> = HashMap::new();
        for (index, section) in self.changelog.sections.iter().enumerate() {
            for (type_index, kind) in section.types.iter().enumerate() {
                if !self.commit.types.iter().any(|accepted| accepted == kind) {
                    return Err(config_error(format!(
                        "changelog.sections[{index}].types[{type_index}]: `{kind}` is not one of commit.types"
                    )));
                }
                if let Some(previous) = mapped.insert(kind.as_str(), index)
                    && previous != index
                {
                    return Err(config_error(format!(
                        "changelog.sections[{index}].types[{type_index}]: `{kind}` already maps to changelog.sections[{previous}]"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Loads the config for a working directory.
///
/// With `explicit`, that file is loaded and must exist and sit inside the
/// worktree. Otherwise each directory from `cwd` up to the git toplevel is
/// searched, nearest first; outside a worktree only `cwd` is searched.
///
/// # Errors
///
/// Returns [`Error::Config`] for a missing or out-of-worktree `--config` and
/// for an invalid config file, and [`Error::Io`] when a file cannot be read.
pub fn load(cwd: &Path, explicit: Option<&Path>) -> Result<LoadedConfig, Error> {
    let root = worktree_root(cwd);
    if let Some(explicit) = explicit {
        let candidate = if explicit.is_absolute() {
            explicit.to_path_buf()
        } else {
            cwd.join(explicit)
        };
        if !candidate.is_file() {
            return Err(config_error(format!(
                "config file `{}` does not exist",
                candidate.display()
            )));
        }
        let canonical = fs::canonicalize(&candidate).map_err(|source| Error::Io {
            path: candidate,
            source,
        })?;
        if let Some(root) = &root {
            let canonical_root = fs::canonicalize(root).map_err(|source| Error::Io {
                path: root.clone(),
                source,
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err(config_error(format!(
                    "config file `{}` is outside the worktree `{}`",
                    canonical.display(),
                    canonical_root.display()
                )));
            }
        }
        let config_root = root.unwrap_or_else(|| parent_or(&canonical, cwd));
        return read(canonical, config_root);
    }

    let found = discover(cwd, root.as_deref());
    let config_root = root.unwrap_or_else(|| {
        found
            .as_deref()
            .map_or_else(|| cwd.to_path_buf(), |path| parent_or(path, cwd))
    });
    match found {
        Some(path) => read(path, config_root),
        None => Ok(LoadedConfig {
            config: Config::default(),
            root: config_root,
            path: None,
        }),
    }
}

/// The nearest ancestor of `start` that contains a `.git` entry.
#[must_use]
pub fn worktree_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|directory| directory.join(".git").exists())
        .map(Path::to_path_buf)
}

fn read(path: PathBuf, root: PathBuf) -> Result<LoadedConfig, Error> {
    let text = fs::read_to_string(&path).map_err(|source| Error::Io {
        path: path.clone(),
        source,
    })?;
    Ok(LoadedConfig {
        config: Config::from_toml(&text)?,
        root,
        path: Some(path),
    })
}

fn discover(cwd: &Path, root: Option<&Path>) -> Option<PathBuf> {
    let mut directory = Some(cwd);
    while let Some(current) = directory {
        let candidate = current.join("conventions.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if root.is_none() || root == Some(current) {
            break;
        }
        directory = current.parent();
    }
    None
}

fn parent_or(path: &Path, fallback: &Path) -> PathBuf {
    path.parent()
        .map_or_else(|| fallback.to_path_buf(), Path::to_path_buf)
}

fn table_table<'a>(table: &'a toml::Table, name: &str) -> Result<Option<&'a toml::Table>, Error> {
    table.get(name).map_or(Ok(None), |value| {
        value
            .as_table()
            .map(Some)
            .ok_or_else(|| config_error(format!("{name}: expected a table")))
    })
}

fn check_sections(changelog: &toml::Table) -> Result<(), Error> {
    let Some(sections) = changelog.get("sections").and_then(toml::Value::as_array) else {
        return Ok(());
    };
    for (index, section) in sections.iter().enumerate() {
        if let Some(table) = section.as_table() {
            reject_unknown(
                table,
                &SECTION_KEYS,
                &format!("changelog.sections[{index}]"),
            )?;
        }
    }
    Ok(())
}

fn check_packages(version: &toml::Table) -> Result<(), Error> {
    let Some(packages) = version.get("packages").and_then(toml::Value::as_array) else {
        return Ok(());
    };
    for (index, package) in packages.iter().enumerate() {
        let Some(table) = package.as_table() else {
            continue;
        };
        let prefix = format!("version.packages[{index}]");
        reject_unknown(table, &PACKAGE_KEYS, &prefix)?;
        if let Some(files) = table.get("files").and_then(toml::Value::as_array) {
            for (file_index, file) in files.iter().enumerate() {
                if let Some(file) = file.as_table() {
                    reject_unknown(file, &TARGET_KEYS, &format!("{prefix}.files[{file_index}]"))?;
                }
            }
        }
        check_lockfiles(table, &prefix)?;
        check_dependents(table, &prefix)?;
    }
    Ok(())
}

fn check_dependents(package: &toml::Table, prefix: &str) -> Result<(), Error> {
    let Some(dependents) = package.get("dependents") else {
        return Ok(());
    };
    let Some(dependents) = dependents.as_table() else {
        return Err(config_error(format!(
            "{prefix}.dependents: expected a table"
        )));
    };
    let prefix = format!("{prefix}.dependents");
    reject_unknown(dependents, &DEPENDENT_KEYS, &prefix)?;
    let Some(manifest) = dependents.get("manifest") else {
        return Err(config_error(format!("{prefix}.manifest: required")));
    };
    let Some(manifest) = manifest.as_str() else {
        return Err(config_error(format!("{prefix}.manifest: must be a string")));
    };
    check_relative(Path::new(manifest), &format!("{prefix}.manifest"))?;
    let extension = Path::new(manifest).extension().and_then(OsStr::to_str);
    if !matches!(extension, Some("toml" | "json")) {
        return Err(config_error(format!(
            "{prefix}.manifest: `{manifest}` must end in `.toml` or `.json`"
        )));
    }
    let Some(name_key) = dependents.get("name-key") else {
        return Err(config_error(format!("{prefix}.name-key: required")));
    };
    let Some(name_key) = name_key.as_str() else {
        return Err(config_error(format!("{prefix}.name-key: must be a string")));
    };
    check_key_without_wildcard(name_key, &format!("{prefix}.name-key"))?;
    let tables = dependents.get("tables").and_then(toml::Value::as_array);
    if let Some(tables) = tables {
        for (index, table) in tables.iter().enumerate() {
            let Some(table) = table.as_str() else {
                return Err(config_error(format!(
                    "{prefix}.tables[{index}]: must be a string"
                )));
            };
            check_table_key(table, &format!("{prefix}.tables[{index}]"))?;
        }
    }
    let has_tables = tables.is_some_and(|tables| !tables.is_empty());
    match dependents.get("requirement") {
        Some(requirement) if !matches!(requirement.as_str(), Some("cargo" | "npm")) => {
            let shown = requirement
                .as_str()
                .map_or_else(|| requirement.to_string(), str::to_owned);
            return Err(config_error(format!(
                "{prefix}.requirement: `{shown}` must be `cargo` or `npm`"
            )));
        }
        None if has_tables => {
            return Err(config_error(format!(
                "{prefix}.requirement: required when `tables` is not empty"
            )));
        }
        _ => {}
    }
    if let Some(rename_key) = dependents.get("rename-key") {
        let Some(rename_key) = rename_key.as_str() else {
            return Err(config_error(format!(
                "{prefix}.rename-key: must be a string"
            )));
        };
        check_key_without_wildcard(rename_key, &format!("{prefix}.rename-key"))?;
    }
    if let Some(workspace) = dependents.get("workspace") {
        let Some(workspace) = workspace.as_table() else {
            return Err(config_error(format!(
                "{prefix}.workspace: expected a table"
            )));
        };
        reject_unknown(workspace, &WORKSPACE_KEYS, &format!("{prefix}.workspace"))?;
        for field in WORKSPACE_KEYS {
            let Some(value) = workspace.get(field) else {
                return Err(config_error(format!(
                    "{prefix}.workspace.{field}: required"
                )));
            };
            let Some(value) = value.as_str() else {
                return Err(config_error(format!(
                    "{prefix}.workspace.{field}: must be a string"
                )));
            };
            check_key_without_wildcard(value, &format!("{prefix}.workspace.{field}"))?;
        }
    }
    Ok(())
}

fn check_lockfiles(package: &toml::Table, prefix: &str) -> Result<(), Error> {
    let Some(lockfiles) = package.get("lockfiles").and_then(toml::Value::as_array) else {
        return Ok(());
    };
    for (index, lockfile) in lockfiles.iter().enumerate() {
        let Some(lockfile) = lockfile.as_table() else {
            continue;
        };
        let prefix = format!("{prefix}.lockfiles[{index}]");
        reject_unknown(lockfile, &LOCKFILE_KEYS, &prefix)?;
        if !matches!(
            lockfile.get("format").and_then(toml::Value::as_str),
            Some("toml" | "json")
        ) {
            return Err(config_error(format!(
                "{prefix}.format: must be `toml` or `json`"
            )));
        }
        let Some(path) = lockfile.get("path").and_then(toml::Value::as_str) else {
            return Err(config_error(format!("{prefix}.path: required")));
        };
        if path.is_empty() {
            return Err(config_error(format!(
                "{prefix}.path: must be a relative path inside the repository"
            )));
        }
        check_relative(Path::new(path), &format!("{prefix}.path"))?;
        let Some(key) = lockfile.get("key").and_then(toml::Value::as_str) else {
            return Err(config_error(format!("{prefix}.key: required")));
        };
        check_key(key, &format!("{prefix}.key"))?;
        if let Some(where_table) = lockfile.get("where") {
            let Some(where_table) = where_table.as_table() else {
                return Err(config_error(format!(
                    "{prefix}.where: must be a table of strings"
                )));
            };
            for (field, value) in where_table {
                if !value.is_str() {
                    return Err(config_error(format!(
                        "{prefix}.where.{field}: must be a string"
                    )));
                }
            }
        }
        if let Some(absent) = lockfile.get("absent")
            && !absent
                .as_array()
                .is_some_and(|values| values.iter().all(toml::Value::is_str))
        {
            return Err(config_error(format!(
                "{prefix}.absent: must be a list of strings"
            )));
        }
    }
    Ok(())
}

fn reject_unknown(table: &toml::Table, allowed: &[&str], prefix: &str) -> Result<(), Error> {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(config_error(format!("unknown key `{prefix}.{key}`")));
        }
    }
    Ok(())
}

fn section<T>(table: &toml::Table, name: &str) -> Result<T, Error>
where
    T: DeserializeOwned + Default,
{
    table.get(name).map_or_else(
        || Ok(T::default()),
        |value| {
            value
                .clone()
                .try_into()
                .map_err(|error: toml::de::Error| config_error(format!("{name}: {error}")))
        },
    )
}

fn validate_target(
    package_index: usize,
    file_index: usize,
    file: &Target,
    package: &Package,
    keys: &mut HashMap<(PathBuf, String), (usize, usize)>,
    patterns: &mut HashMap<(PathBuf, String), (usize, usize)>,
) -> Result<(), Error> {
    let prefix = format!("version.packages[{package_index}].files[{file_index}]");
    check_relative(&file.path, &format!("{prefix}.path"))?;
    if !file.path.starts_with(&package.path) {
        return Err(config_error(format!(
            "{prefix}.path: `{}` must be inside the package path `{}`",
            file.path.display(),
            package.path.display()
        )));
    }
    let format = format_name(file.format);
    match file.format {
        TargetFormat::Toml | TargetFormat::Json => {
            if let Some(pattern) = &file.regex {
                return Err(config_error(format!(
                    "{prefix}.regex: `{pattern}` is not allowed when format is `{format}`"
                )));
            }
            let Some(key) = &file.key else {
                return Err(config_error(format!(
                    "{prefix}.key: required when format is `{format}`"
                )));
            };
            check_key(key, &format!("{prefix}.key"))?;
            let pair = (file.path.clone(), key.clone());
            if let Some((previous_package, previous_file)) =
                keys.insert(pair, (package_index, file_index))
            {
                return Err(config_error(format!(
                    "{prefix}.key: `{}` with key `{key}` duplicates version.packages[{previous_package}].files[{previous_file}]",
                    file.path.display()
                )));
            }
        }
        TargetFormat::Regex => {
            if let Some(key) = &file.key {
                return Err(config_error(format!(
                    "{prefix}.key: `{key}` is not allowed when format is `regex`"
                )));
            }
            let Some(pattern) = &file.regex else {
                return Err(config_error(format!(
                    "{prefix}.regex: required when format is `regex`"
                )));
            };
            let compiled = regex::Regex::new(pattern).map_err(|error| {
                config_error(format!(
                    "{prefix}.regex: `{pattern}` is not a valid regular expression: {error}"
                ))
            })?;
            let groups = compiled.captures_len().saturating_sub(1);
            if groups != 1 {
                return Err(config_error(format!(
                    "{prefix}.regex: `{pattern}` must have exactly one capture group, found {groups}"
                )));
            }
            let pair = (file.path.clone(), pattern.clone());
            if let Some((previous_package, previous_file)) =
                patterns.insert(pair, (package_index, file_index))
            {
                return Err(config_error(format!(
                    "{prefix}.regex: `{}` with `{pattern}` duplicates version.packages[{previous_package}].files[{previous_file}]",
                    file.path.display()
                )));
            }
        }
    }
    Ok(())
}

const fn format_name(format: TargetFormat) -> &'static str {
    match format {
        TargetFormat::Toml => "toml",
        TargetFormat::Json => "json",
        TargetFormat::Regex => "regex",
    }
}

fn check_key(key: &str, label: &str) -> Result<(), Error> {
    if !valid_key(key, Wildcard::Inner) {
        return Err(config_error(format!(
            "{label}: `{key}` must be dotted segments of bare names, quoted strings, or `*`"
        )));
    }
    Ok(())
}

fn check_table_key(key: &str, label: &str) -> Result<(), Error> {
    if !valid_key(key, Wildcard::Anywhere) {
        return Err(config_error(format!(
            "{label}: `{key}` must be dotted segments of bare names, quoted strings, or `*`"
        )));
    }
    Ok(())
}

fn check_key_without_wildcard(key: &str, label: &str) -> Result<(), Error> {
    if !valid_key(key, Wildcard::Forbidden) {
        return Err(config_error(format!(
            "{label}: `{key}` must be dotted segments of bare names or quoted strings"
        )));
    }
    Ok(())
}

/// Where `*` may appear in a key.
#[derive(Clone, Copy)]
enum Wildcard {
    /// Nowhere.
    Forbidden,
    /// Every segment but the last, which names a field to set.
    Inner,
    /// Any segment, including the last, which names a table.
    Anywhere,
}

fn valid_key(key: &str, wildcard: Wildcard) -> bool {
    let Some(parsed) = Key::parse(key) else {
        return false;
    };
    match wildcard {
        Wildcard::Forbidden => !parsed.has_wildcard(),
        Wildcard::Anywhere => true,
        Wildcard::Inner => !matches!(parsed.segments.last(), Some(KeySegment::Wildcard)),
    }
}

fn check_relative(path: &Path, label: &str) -> Result<(), Error> {
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(config_error(format!(
                "{label}: `{}` must be a relative path inside the repository",
                path.display()
            )));
        }
    }
    Ok(())
}

fn unknown_section(key: &str) -> Error {
    config_error(format!("unknown section `{key}`"))
}

const fn config_error(message: String) -> Error {
    Error::Config { message }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, Error> {
        Config::from_toml(text)
    }

    #[test]
    fn defaults_match_the_house_style() {
        let config = parse("").unwrap();
        assert_eq!(config.commit.types.len(), 11);
        assert_eq!(config.commit.header_length, 100);
        assert_eq!(config.commit.body_line_length, 100);
        assert_eq!(config.commit.footer_line_length, 100);
        assert!(!config.commit.allow_empty_scope);
        assert!(config.commit.ignore_merge_commits);
        assert!(config.commit.ignore_fixup_squash);
        assert_eq!(config.version.tag_template, "v{version}");
        assert_eq!(config.version.first_version.to_string(), "0.1.0");
        assert_eq!(config.version.breaking_pre_1, BreakingPre1::Minor);
    }

    #[test]
    fn commit_section_overrides_defaults() {
        let config = parse(
            r#"
[commit]
types = ["feat", "fix"]
scopes = ["api", "web"]
header-length = 72
body-line-length = 80
footer-line-length = 90
allow-empty-scope = true
ignore-merge-commits = false
ignore-fixup-squash = false
"#,
        )
        .unwrap();
        assert_eq!(config.commit.types, ["feat", "fix"]);
        assert_eq!(config.commit.scopes, ["api", "web"]);
        assert_eq!(config.commit.header_length, 72);
        assert_eq!(config.commit.body_line_length, 80);
        assert_eq!(config.commit.footer_line_length, 90);
        assert!(config.commit.allow_empty_scope);
        assert!(!config.commit.ignore_merge_commits);
        assert!(!config.commit.ignore_fixup_squash);
    }

    #[test]
    fn unknown_section_names_the_path() {
        let error = parse("[commitz]\n").unwrap_err().to_string();
        assert!(error.contains("commitz"), "{error}");
    }

    #[test]
    fn unknown_commit_key_names_the_path() {
        let error = parse("[commit]\nheader-lenght = 72\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("commit.header-lenght"), "{error}");
    }

    #[test]
    fn unknown_version_package_key_names_the_path() {
        let error = parse("[[version.packages]]\nname = \"api\"\npath = \"api\"\nnope = 1\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("version.packages[0].nope"), "{error}");
    }

    #[test]
    fn wrong_field_type_names_the_section() {
        let error = parse("[commit]\nheader-length = \"long\"\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("commit"), "{error}");
    }

    #[test]
    fn invalid_types_and_scopes_are_rejected() {
        assert!(parse("[commit]\ntypes = [\"Feat\"]\n").is_err());
        assert!(parse("[commit]\ntypes = [\"feat\", \"feat\"]\n").is_err());
        assert!(parse("[commit]\nscopes = [\"a b\"]\n").is_err());
        assert!(parse("[commit]\nscopes = [\"a(b)\"]\n").is_err());
        assert!(parse("[commit]\nscopes = [\"\"]\n").is_err());
        assert!(parse("[commit]\nheader-length = 0\n").is_err());
    }

    #[test]
    fn a_mapped_type_must_be_an_accepted_commit_type() {
        let error = parse(
            r#"
[[changelog.sections]]
title = "Added"
types = ["feat", "custom"]
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("changelog.sections[0].types[1]"), "{error}");
        assert!(error.contains("custom"), "{error}");
    }

    #[test]
    fn a_type_maps_to_one_section() {
        let error = parse(
            r#"
[[changelog.sections]]
title = "Added"
types = ["feat"]

[[changelog.sections]]
title = "Extra"
types = ["feat"]
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("changelog.sections[1].types[0]"), "{error}");
        assert!(error.contains("feat"), "{error}");
    }

    #[test]
    fn escaping_package_paths_name_the_path() {
        for path in ["../api", "/api"] {
            let error = parse(&format!(
                "[[version.packages]]\nname = \"api\"\npath = \"{path}\"\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(error.contains("version.packages[0].path"), "{error}");
            assert!(error.contains(path), "{error}");
        }
    }

    #[test]
    fn package_file_paths_must_stay_inside_the_repository() {
        for (key, value) in [
            ("manifest", "../Cargo.toml"),
            ("changelog", "/CHANGELOG.md"),
        ] {
            let error = parse(&format!(
                "[[version.packages]]\nname = \"api\"\npath = \"api\"\n{key} = \"{value}\"\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(
                error.contains(&format!("version.packages[0].{key}")),
                "{error}"
            );
            assert!(error.contains(value), "{error}");
        }

        let error = parse(
            r#"
[[version.packages]]
name = "api"
path = "api"

[[version.packages.files]]
path = "../version.rs"
format = "regex"
regex = "VERSION = \"([0-9.]+)\""
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("version.packages[0].files[0].path"),
            "{error}"
        );
        assert!(error.contains("../version.rs"), "{error}");
    }

    #[test]
    fn a_dot_package_path_names_the_path() {
        let error = parse("[[version.packages]]\nname = \"api\"\npath = \".\"\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("version.packages[0].path"), "{error}");
    }

    #[test]
    fn duplicate_package_names_are_rejected() {
        let error = parse(
            r#"
[[version.packages]]
name = "api"
path = "a"

[[version.packages]]
name = "api"
path = "b"
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("version.packages[1].name"), "{error}");
        assert!(error.contains("api"), "{error}");
    }

    #[test]
    fn duplicate_and_nested_package_paths_are_rejected() {
        let duplicate = parse(
            r#"
[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages]]
name = "web"
path = "crates/api"
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(
            duplicate.contains("version.packages[1].path"),
            "{duplicate}"
        );
        assert!(duplicate.contains("crates/api"), "{duplicate}");

        let nested = parse(
            r#"
[[version.packages]]
name = "api"
path = "crates"

[[version.packages]]
name = "web"
path = "crates/web"
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(nested.contains("version.packages[1].path"), "{nested}");
        assert!(nested.contains("crates/web"), "{nested}");
    }

    #[test]
    fn tag_templates_are_validated() {
        let missing_package = parse(
            r#"
[version]
tag-template = "v{version}"

[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages]]
name = "web"
path = "web"
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(
            missing_package.contains("version.tag-template"),
            "{missing_package}"
        );
        assert!(missing_package.contains("{package}"), "{missing_package}");

        let twice = parse("[version]\ntag-template = \"v{version}{version}\"\n")
            .unwrap_err()
            .to_string();
        assert!(twice.contains("version.tag-template"), "{twice}");

        let unknown = parse("[version]\ntag-template = \"v{version}-{tag}\"\n")
            .unwrap_err()
            .to_string();
        assert!(unknown.contains("{tag}"), "{unknown}");
    }

    #[test]
    fn type_bumps_must_name_an_accepted_type() {
        let unknown = parse("[version.type-bumps]\nsecurity = \"patch\"\n")
            .unwrap_err()
            .to_string();
        assert!(unknown.contains("version.type-bumps.security"), "{unknown}");

        let revert = parse("[version.type-bumps]\nrevert = \"patch\"\n")
            .unwrap_err()
            .to_string();
        assert!(revert.contains("version.type-bumps.revert"), "{revert}");
    }

    #[test]
    fn first_version_is_stable_and_drops_build_metadata() {
        let prerelease = parse("[version]\nfirst-version = \"1.0.0-rc.1\"\n")
            .unwrap_err()
            .to_string();
        assert!(prerelease.contains("version.first-version"), "{prerelease}");

        let config = parse("[version]\nfirst-version = \"1.0.0+build.5\"\n").unwrap();
        assert_eq!(config.version.first_version.to_string(), "1.0.0");
    }

    #[test]
    fn monorepo_defaults_to_package_tag_template() {
        let config = parse(
            r#"
[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages]]
name = "web"
path = "web"
"#,
        )
        .unwrap();
        assert_eq!(config.version.tag_template, "{package}-v{version}");
    }

    #[test]
    fn changelog_sections_and_targets_parse() {
        let config = parse(
            r#"
[[changelog.sections]]
title = "Added"
types = ["feat"]

[version.type-bumps]
docs = "patch"

[[version.packages]]
name = "api"
path = "crates/api"
manifest = "none"

[[version.packages.files]]
path = "crates/api/src/version.rs"
format = "regex"
regex = "VERSION: &str = \"([0-9.]+)\""
"#,
        )
        .unwrap();
        assert_eq!(config.changelog.sections[0].title, "Added");
        assert_eq!(
            config.version.type_bumps.get("docs"),
            Some(&TypeBump::Patch)
        );
        assert_eq!(config.version.packages[0].manifest, Manifest::Disabled);
        assert_eq!(
            config.version.packages[0].files[0].format,
            TargetFormat::Regex
        );
    }

    fn target_config(lines: &str) -> Result<Config, Error> {
        parse(&format!(
            "[[version.packages]]\nname = \"api\"\npath = \"api\"\n\n[[version.packages.files]]\n{lines}"
        ))
    }

    fn target_key(key: &str) -> Result<Config, Error> {
        target_config(&format!(
            "path = \"api/version.toml\"\nformat = \"toml\"\nkey = '{key}'\n"
        ))
    }

    #[test]
    fn targets_require_the_field_matching_their_format() {
        let missing_key = target_config("path = \"api/version.toml\"\nformat = \"toml\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            missing_key.contains("version.packages[0].files[0].key"),
            "{missing_key}"
        );

        let stray_regex = target_config(
            "path = \"api/version.json\"\nformat = \"json\"\nkey = \"version\"\nregex = \"(1)\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(
            stray_regex.contains("version.packages[0].files[0].regex"),
            "{stray_regex}"
        );

        let missing_regex = target_config("path = \"api/version.go\"\nformat = \"regex\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            missing_regex.contains("version.packages[0].files[0].regex"),
            "{missing_regex}"
        );

        let stray_key = target_config(
            "path = \"api/version.go\"\nformat = \"regex\"\nkey = \"version\"\nregex = \"([0-9.]+)\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(
            stray_key.contains("version.packages[0].files[0].key"),
            "{stray_key}"
        );
    }

    fn lockfile_config(lines: &str) -> Result<Config, Error> {
        parse(&format!(
            "[[version.packages]]\nname = \"api\"\npath = \"api\"\n\n[[version.packages.lockfiles]]\n{lines}"
        ))
    }

    #[test]
    fn a_lockfile_rule_parses() {
        let config = lockfile_config(
            "path = \"Cargo.lock\"\nformat = \"toml\"\nkey = \"package.*.version\"\nwhere = { name = \"{package}\" }\nabsent = [\"source\"]\n",
        )
        .unwrap();
        let rule = &config.version.packages[0].lockfiles[0];
        assert_eq!(rule.path, Path::new("Cargo.lock"));
        assert_eq!(rule.format, TargetFormat::Toml);
        assert_eq!(rule.key, "package.*.version");
        assert_eq!(
            rule.r#where.get("name").map(String::as_str),
            Some("{package}")
        );
        assert_eq!(rule.absent, ["source"]);
    }

    #[test]
    fn lockfile_formats_are_toml_or_json() {
        for format in ["regex", "yaml"] {
            let error = lockfile_config(&format!(
                "path = \"Cargo.lock\"\nformat = \"{format}\"\nkey = \"version\"\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(
                error.contains("version.packages[0].lockfiles[0].format"),
                "{error}"
            );
            assert!(error.contains("must be `toml` or `json`"), "{error}");
        }
    }

    #[test]
    fn lockfile_paths_must_be_relative() {
        for path in ["", "/Cargo.lock", "../Cargo.lock"] {
            let error = lockfile_config(&format!(
                "path = \"{path}\"\nformat = \"toml\"\nkey = \"version\"\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(
                error.contains("version.packages[0].lockfiles[0].path"),
                "{error}"
            );
        }
        let missing = lockfile_config("format = \"toml\"\nkey = \"version\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            missing.contains("version.packages[0].lockfiles[0].path"),
            "{missing}"
        );
    }

    #[test]
    fn lockfile_predicates_are_typed() {
        let where_value = lockfile_config(
            "path = \"Cargo.lock\"\nformat = \"toml\"\nkey = \"version\"\nwhere = { name = 1 }\n",
        )
        .unwrap_err()
        .to_string();
        assert!(
            where_value.contains("version.packages[0].lockfiles[0].where.name"),
            "{where_value}"
        );
        assert!(where_value.contains("must be a string"), "{where_value}");

        let absent = lockfile_config(
            "path = \"Cargo.lock\"\nformat = \"toml\"\nkey = \"version\"\nabsent = \"source\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(
            absent.contains("version.packages[0].lockfiles[0].absent"),
            "{absent}"
        );
        assert!(absent.contains("must be a list of strings"), "{absent}");
    }

    #[test]
    fn quoted_and_wildcard_key_segments_parse() {
        for key in [
            "version",
            "project.version",
            "package.*.version",
            "packages[\"\"].version",
            "packages[\"packages/foo\"].version",
            "packages[\"a.b\"].version",
            "[\"a\"].b",
        ] {
            lockfile_config(&format!(
                "path = \"Cargo.lock\"\nformat = \"toml\"\nkey = '{key}'\n"
            ))
            .unwrap_or_else(|error| panic!("lockfile key `{key}`: {error}"));
            target_key(key).unwrap_or_else(|error| panic!("target key `{key}`: {error}"));
        }
        target_key(r#"a["b\"c"].d"#).unwrap();
        target_key(r#"a["b\\c"].d"#).unwrap();
    }

    #[test]
    fn invalid_keys_are_rejected() {
        for key in [
            "",
            "a..b",
            "a.b c",
            "packages[0].version",
            "a.\"b\"",
            "[\"a]",
            "a.*.",
            "a*",
            "*",
            "package.*",
            r#"a["b\q"].d"#,
        ] {
            let error = target_key(key).unwrap_err().to_string();
            assert!(
                error.contains("version.packages[0].files[0].key"),
                "{error}"
            );
            let rule = lockfile_config(&format!(
                "path = \"Cargo.lock\"\nformat = \"toml\"\nkey = '{key}'\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(
                rule.contains("version.packages[0].lockfiles[0].key"),
                "{rule}"
            );
        }
        target_key("project.version").unwrap();
    }

    fn dependents_config(lines: &str) -> Result<Config, Error> {
        parse(&format!(
            "[[version.packages]]\nname = \"api\"\npath = \"api\"\n\n[version.packages.dependents]\n{lines}"
        ))
    }

    fn dependents_with(lines: &str) -> Result<Config, Error> {
        dependents_config(&format!(
            "manifest = \"api/Cargo.toml\"\nname-key = \"package.name\"\n{lines}"
        ))
    }

    #[test]
    fn a_cargo_dependents_section_parses() {
        let config = dependents_config(
            "manifest = \"api/Cargo.toml\"\nname-key = \"package.name\"\ntables = [\"dependencies\", \"target.*.dependencies\"]\nrequirement = \"cargo\"\nrename-key = \"package\"\nworkspace = { table = \"workspace.dependencies\", marker = \"workspace\" }\n",
        )
        .unwrap();
        let dependents = config.version.packages[0].dependents.as_ref().unwrap();
        assert_eq!(dependents.manifest, Path::new("api/Cargo.toml"));
        assert_eq!(dependents.name_key, "package.name");
        assert_eq!(dependents.tables, ["dependencies", "target.*.dependencies"]);
        assert_eq!(dependents.requirement, Some(Requirement::Cargo));
        assert_eq!(dependents.rename_key.as_deref(), Some("package"));
        let workspace = dependents.workspace.as_ref().unwrap();
        assert_eq!(workspace.table, "workspace.dependencies");
        assert_eq!(workspace.marker, "workspace");
    }

    #[test]
    fn an_npm_dependents_section_parses() {
        let config = dependents_config(
            "manifest = \"api/package.json\"\nname-key = \"name\"\ntables = [\"dependencies\", \"devDependencies\", \"peerDependencies\", \"optionalDependencies\"]\nrequirement = \"npm\"\n",
        )
        .unwrap();
        let dependents = config.version.packages[0].dependents.as_ref().unwrap();
        assert_eq!(dependents.manifest, Path::new("api/package.json"));
        assert_eq!(dependents.name_key, "name");
        assert_eq!(dependents.tables.len(), 4);
        assert_eq!(dependents.requirement, Some(Requirement::Npm));
        assert!(dependents.rename_key.is_none());
        assert!(dependents.workspace.is_none());
    }

    #[test]
    fn dependents_manifests_must_be_relative_toml_or_json() {
        for manifest in [
            "",
            "/api/Cargo.toml",
            "../Cargo.toml",
            "api/Cargo.yaml",
            "api/Cargo.TOML",
        ] {
            let error = dependents_config(&format!(
                "manifest = \"{manifest}\"\nname-key = \"package.name\"\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(
                error.contains("version.packages[0].dependents.manifest"),
                "{error}"
            );
        }
        let missing = dependents_config("name-key = \"package.name\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            missing.contains("version.packages[0].dependents.manifest"),
            "{missing}"
        );
        let extension =
            dependents_config("manifest = \"api/Cargo.yaml\"\nname-key = \"package.name\"\n")
                .unwrap_err()
                .to_string();
        assert!(
            extension.contains("must end in `.toml` or `.json`"),
            "{extension}"
        );
    }

    #[test]
    fn dependents_keys_are_validated() {
        let name_key = dependents_config("manifest = \"api/Cargo.toml\"\nname-key = \"a..b\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            name_key.contains("version.packages[0].dependents.name-key"),
            "{name_key}"
        );

        let table = dependents_with("tables = [\"a..b\"]\nrequirement = \"cargo\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            table.contains("version.packages[0].dependents.tables[0]"),
            "{table}"
        );

        let rename_key = dependents_with("rename-key = \"a b\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            rename_key.contains("version.packages[0].dependents.rename-key"),
            "{rename_key}"
        );

        let workspace_table =
            dependents_with("workspace = { table = \"a..b\", marker = \"workspace\" }\n")
                .unwrap_err()
                .to_string();
        assert!(
            workspace_table.contains("version.packages[0].dependents.workspace.table"),
            "{workspace_table}"
        );

        let workspace_marker = dependents_with(
            "workspace = { table = \"workspace.dependencies\", marker = \"a..b\" }\n",
        )
        .unwrap_err()
        .to_string();
        assert!(
            workspace_marker.contains("version.packages[0].dependents.workspace.marker"),
            "{workspace_marker}"
        );

        let unknown = dependents_with("unknown = 1\n").unwrap_err().to_string();
        assert!(
            unknown.contains("unknown key `version.packages[0].dependents.unknown`"),
            "{unknown}"
        );
    }

    #[test]
    fn dependents_keys_reject_wildcards_except_tables() {
        for (field, value) in [
            ("name-key", "\"package.*\""),
            ("rename-key", "\"*\""),
            (
                "workspace",
                "{ table = \"workspace.*\", marker = \"workspace\" }",
            ),
            (
                "workspace",
                "{ table = \"workspace.dependencies\", marker = \"*\" }",
            ),
        ] {
            let name_key = if field == "name-key" {
                ""
            } else {
                "name-key = \"package.name\"\n"
            };
            let error = dependents_config(&format!(
                "manifest = \"api/Cargo.toml\"\n{name_key}{field} = {value}\n"
            ))
            .unwrap_err()
            .to_string();
            assert!(
                error.contains(&format!("version.packages[0].dependents.{field}")),
                "{error}"
            );
            assert!(
                error.contains("must be dotted segments of bare names or quoted strings"),
                "{error}"
            );
        }
        for tables in [
            "[\"target.*.dependencies\"]",
            "[\"target.*\"]",
            "[\"dependencies.*\"]",
            "[\"*\"]",
        ] {
            dependents_with(&format!("tables = {tables}\nrequirement = \"cargo\"\n")).unwrap();
        }
    }

    #[test]
    fn dependents_requirement_is_required_with_tables() {
        let missing = dependents_with("tables = [\"dependencies\"]\n")
            .unwrap_err()
            .to_string();
        assert!(
            missing.contains("version.packages[0].dependents.requirement"),
            "{missing}"
        );
        assert!(
            missing.contains("required when `tables` is not empty"),
            "{missing}"
        );

        let unknown = dependents_with("tables = [\"dependencies\"]\nrequirement = \"yarn\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            unknown.contains("version.packages[0].dependents.requirement"),
            "{unknown}"
        );
        assert!(unknown.contains("must be `cargo` or `npm`"), "{unknown}");

        dependents_with("tables = []\n").unwrap();
    }

    #[test]
    fn regex_targets_need_exactly_one_capture_group() {
        let none =
            target_config("path = \"api/version.go\"\nformat = \"regex\"\nregex = \"[0-9.]+\"\n")
                .unwrap_err()
                .to_string();
        assert!(none.contains("exactly one capture group"), "{none}");

        let two = target_config(
            "path = \"api/version.go\"\nformat = \"regex\"\nregex = \"([0-9]+)\\\\.([0-9]+)\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(two.contains("exactly one capture group"), "{two}");

        let invalid =
            target_config("path = \"api/version.go\"\nformat = \"regex\"\nregex = \"([0-9.\"\n")
                .unwrap_err()
                .to_string();
        assert!(
            invalid.contains("not a valid regular expression"),
            "{invalid}"
        );
    }

    #[test]
    fn target_paths_must_be_inside_the_package() {
        let error =
            target_config("path = \"other/version.toml\"\nformat = \"toml\"\nkey = \"version\"\n")
                .unwrap_err()
                .to_string();
        assert!(error.contains("must be inside the package path"), "{error}");
    }

    #[test]
    fn duplicate_targets_are_rejected() {
        let duplicate_key = parse(
            r#"
[[version.packages]]
name = "api"
path = "api"

[[version.packages.files]]
path = "api/pyproject.toml"
format = "toml"
key = "project.version"

[[version.packages.files]]
path = "api/pyproject.toml"
format = "toml"
key = "project.version"
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(
            duplicate_key.contains("duplicates version.packages[0].files[0]"),
            "{duplicate_key}"
        );

        let duplicate_regex = parse(
            r#"
[[version.packages]]
name = "api"
path = "api"

[[version.packages.files]]
path = "api/version.go"
format = "regex"
regex = "([0-9.]+)"

[[version.packages.files]]
path = "api/version.go"
format = "regex"
regex = "([0-9.]+)"
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(
            duplicate_regex.contains("duplicates version.packages[0].files[0]"),
            "{duplicate_regex}"
        );
    }

    #[test]
    fn manifest_paths_must_be_cargo_or_npm() {
        let error = parse("[[version.packages]]\nname = \"api\"\npath = \"api\"\nmanifest = \"api/version.toml\"\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("version.packages[0].manifest"), "{error}");

        parse(
            "[[version.packages]]\nname = \"api\"\npath = \"api\"\nmanifest = \"api/Cargo.toml\"\n",
        )
        .unwrap();
    }

    #[test]
    fn packages_resolve_against_the_repository_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("crates/api")).unwrap();
        fs::create_dir_all(root.join("crates/web")).unwrap();
        fs::write(
            root.join("conventions.toml"),
            r#"
[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages]]
name = "web"
path = "crates/web"
"#,
        )
        .unwrap();

        let packages = load(&root.join("crates/api"), None)
            .unwrap()
            .packages()
            .unwrap();
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name, "api");
        assert_eq!(packages[0].path, Path::new("crates/api"));
        assert_eq!(packages[0].directory, root.join("crates/api"));
        assert_eq!(packages[1].directory, root.join("crates/web"));
    }

    #[test]
    fn resolved_packages_carry_lockfile_rules_in_order() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("crates/api")).unwrap();
        fs::write(
            root.join("conventions.toml"),
            r#"
[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages.lockfiles]]
path = "Cargo.lock"
format = "toml"
key = "package.*.version"

[[version.packages.lockfiles]]
path = "package-lock.json"
format = "json"
key = "packages[\"{path}\"].version"
"#,
        )
        .unwrap();

        let packages = load(root, None).unwrap().packages().unwrap();
        let lockfiles = &packages[0].lockfiles;
        assert_eq!(lockfiles.len(), 2);
        assert_eq!(lockfiles[0].path, Path::new("Cargo.lock"));
        assert_eq!(lockfiles[1].path, Path::new("package-lock.json"));
    }

    #[test]
    fn resolved_packages_carry_the_dependents_section() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("crates/api")).unwrap();
        fs::write(
            root.join("conventions.toml"),
            r#"
[[version.packages]]
name = "api"
path = "crates/api"

[version.packages.dependents]
manifest = "crates/api/Cargo.toml"
name-key = "package.name"
tables = ["dependencies"]
requirement = "cargo"
"#,
        )
        .unwrap();

        let packages = load(root, None).unwrap().packages().unwrap();
        let dependents = packages[0].dependents.as_ref().unwrap();
        assert_eq!(dependents.manifest, Path::new("crates/api/Cargo.toml"));
        assert_eq!(dependents.requirement, Some(Requirement::Cargo));
    }

    #[test]
    fn a_missing_package_directory_names_the_path() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(
            root.join("conventions.toml"),
            "[[version.packages]]\nname = \"api\"\npath = \"crates/api\"\n",
        )
        .unwrap();

        let error = load(root, None)
            .unwrap()
            .packages()
            .unwrap_err()
            .to_string();
        assert!(error.contains("version.packages[0].path"), "{error}");
        assert!(error.contains("crates/api"), "{error}");
    }

    #[test]
    fn a_package_path_that_is_a_file_says_so() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(root.join("crates"), "not a directory\n").unwrap();
        fs::write(
            root.join("conventions.toml"),
            "[[version.packages]]\nname = \"api\"\npath = \"crates\"\n",
        )
        .unwrap();

        let error = load(root, None)
            .unwrap()
            .packages()
            .unwrap_err()
            .to_string();
        assert!(error.contains("not a directory"), "{error}");
        assert!(error.contains("crates"), "{error}");
    }

    #[test]
    fn a_config_without_packages_resolves_the_root_package() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();

        let packages = load(root, None).unwrap().packages().unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].path, Path::new(""));
        assert_eq!(packages[0].directory, root);
        assert_eq!(
            packages[0].name,
            root.file_name().unwrap().to_str().unwrap()
        );
    }

    #[test]
    fn discovery_prefers_the_nearest_config() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::write(
            root.join("conventions.toml"),
            "[commit]\nheader-length = 70\n",
        )
        .unwrap();
        fs::write(
            root.join("sub/conventions.toml"),
            "[commit]\nheader-length = 60\n",
        )
        .unwrap();

        let nearest = load(&root.join("sub/deep"), None).unwrap();
        assert_eq!(nearest.config.commit.header_length, 60);
        assert_eq!(nearest.root, root);

        let top = load(root, None).unwrap();
        assert_eq!(top.config.commit.header_length, 70);
    }

    #[test]
    fn outside_a_worktree_only_the_working_directory_is_searched() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("parent/child")).unwrap();
        fs::write(
            root.join("parent/conventions.toml"),
            "[commit]\nheader-length = 60\n",
        )
        .unwrap();

        let loaded = load(&root.join("parent/child"), None).unwrap();
        assert!(loaded.path.is_none());
        assert_eq!(loaded.config.commit.header_length, 100);
    }

    #[test]
    fn explicit_config_inside_a_worktree_is_used() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".git")).unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("custom.toml"), "[commit]\nheader-length = 50\n").unwrap();

        let loaded = load(&root.join("sub"), Some(Path::new("../custom.toml"))).unwrap();
        assert_eq!(loaded.config.commit.header_length, 50);
        assert_eq!(loaded.root, root);
    }

    #[test]
    fn explicit_config_outside_the_worktree_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("repo/.git")).unwrap();
        fs::write(root.join("outside.toml"), "[commit]\nheader-length = 50\n").unwrap();

        let error = load(&root.join("repo"), Some(Path::new("../outside.toml")))
            .unwrap_err()
            .to_string();
        assert!(error.contains("outside the worktree"), "{error}");
    }

    #[test]
    fn missing_explicit_config_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let error = load(temp.path(), Some(Path::new("nope.toml")))
            .unwrap_err()
            .to_string();
        assert!(error.contains("does not exist"), "{error}");
    }
}
