//! Applies the version and changelog steps of the release transaction.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice;
use gix::refs::transaction::PreviousValue;

use fschangelog::Repository;
use fsconventions::{Key, KeySegment, LoadedConfig, ResolvedPackage, TargetFormat};
use regex::Regex;
use semver::Version;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, TableLike};

use crate::Error;
use crate::plan::{Plan, Step};

/// Reports one progress or note line.
pub type Reporter<'a> = &'a mut dyn FnMut(&str);

/// A failed release step and what the run had already done.
#[derive(Debug)]
pub struct Failure {
    /// The failure that stopped the transaction.
    pub error: Error,
    /// Steps that completed before the failure.
    pub completed: Vec<Step>,
    /// Steps that did not complete, starting with the failing one.
    pub remaining: Vec<Step>,
}

impl Failure {
    /// Returns the process exit code for this failure.
    #[must_use]
    pub const fn code(&self) -> u8 {
        self.error.code()
    }

    /// Returns the error and the completed and remaining steps.
    #[must_use]
    pub fn message(&self) -> String {
        let mut message = self.error.to_string();
        if !self.completed.is_empty() || !self.remaining.is_empty() {
            message.push_str("\nnote: completed steps: ");
            message.push_str(&step_names(&self.completed));
            message.push_str("; remaining: ");
            message.push_str(&step_names(&self.remaining));
        }
        message
    }
}

fn step_names(steps: &[Step]) -> String {
    if steps.is_empty() {
        return "none".to_owned();
    }
    steps
        .iter()
        .map(|step| step.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The standard header a created changelog starts with.
const HEADER: &str = "\
# Changelog

All notable changes to this package are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this package adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

";

#[derive(Debug, Clone)]
struct TargetFile {
    path: PathBuf,
    relative: PathBuf,
    format: TargetFormat,
    key: Option<Key>,
    regex: Option<String>,
}

const PACKAGE_PLACEHOLDER: &str = "{package}";
const PATH_PLACEHOLDER: &str = "{path}";

#[derive(Debug)]
struct LockfileTarget {
    path: PathBuf,
    relative: PathBuf,
    format: TargetFormat,
    key: Key,
    r#where: BTreeMap<String, String>,
    absent: Vec<String>,
}

struct Resolved {
    targets: Vec<TargetFile>,
    lockfiles: Vec<LockfileTarget>,
}

struct ChangelogPlan {
    path: PathBuf,
    relative: PathBuf,
    existing: Option<String>,
    fragment: String,
    linked: bool,
}

struct Validated {
    resolved: Resolved,
    changelog: Option<ChangelogPlan>,
    staged: Vec<PathBuf>,
    commit: Option<CommitIdentity>,
    tag: Option<TagIdentity>,
}

type SigningOptions = gix::objs::signature::sign::Options;

/// The commit identity and signing configuration resolved from git config.
struct CommitIdentity {
    author: gix::actor::Signature,
    committer: gix::actor::Signature,
    signing: Option<SigningOptions>,
}

/// The tagger identity and signing configuration resolved from git config.
struct TagIdentity {
    tagger: gix::actor::Signature,
    signing: Option<SigningOptions>,
}

struct Context<'a> {
    root: &'a Path,
    plan: &'a Plan,
    verbose: bool,
    writer: Option<&'a gix::Repository>,
}

fn writer<'a>(context: &Context<'a>) -> Result<&'a gix::Repository, Error> {
    context
        .writer
        .ok_or_else(|| Error::Environment("the release repository was not opened".to_owned()))
}

/// Runs the planned steps, writing every file through a sibling temporary file.
///
/// Every precondition runs before the first write. On failure, the returned
/// [`Failure`] names the steps that completed and those that remain.
///
/// # Errors
///
/// Returns a [`Failure`] for a validation failure before any write or for the
/// failing step, leaving earlier writes in place.
pub fn apply(
    repository: &Repository,
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    plan: &Plan,
    verbose: bool,
    report: Reporter<'_>,
) -> Result<(), Failure> {
    let mut remaining = plan.steps.clone();
    let writer = if plan
        .steps
        .iter()
        .any(|step| matches!(step, Step::Commit | Step::Tag))
    {
        Some(open_writer(&loaded.root).map_err(|error| Failure {
            error,
            completed: Vec::new(),
            remaining: remaining.clone(),
        })?)
    } else {
        None
    };
    let validated = validate(
        repository,
        loaded,
        package,
        plan,
        writer.as_ref(),
        &mut *report,
    )
    .map_err(|error| Failure {
        error,
        completed: Vec::new(),
        remaining: remaining.clone(),
    })?;
    let context = Context {
        root: &loaded.root,
        plan,
        verbose,
        writer: writer.as_ref(),
    };
    let mut completed = Vec::new();
    while let Some(step) = remaining.first().copied() {
        let outcome = match step {
            Step::Version => run_version(&validated.resolved, loaded, &context, &mut *report),
            Step::Changelog => run_changelog(validated.changelog.as_ref(), &context, &mut *report),
            Step::Commit => run_commit(&validated, &context, &mut *report),
            Step::Tag => run_tag(&validated, &context, &mut *report),
        };
        match outcome {
            Ok(()) => {
                completed.push(step);
                remaining.remove(0);
            }
            Err(error) => {
                return Err(Failure {
                    error,
                    completed,
                    remaining,
                });
            }
        }
    }
    Ok(())
}

fn validate(
    repository: &Repository,
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    plan: &Plan,
    writer: Option<&gix::Repository>,
    report: Reporter<'_>,
) -> Result<Validated, Error> {
    let Some(next) = plan.next.as_ref() else {
        return Err(Error::Repository(format!(
            "{}: nothing to release",
            package.name
        )));
    };
    let resolved = resolve(loaded, package)?;
    let mut values = Vec::with_capacity(resolved.targets.len());
    for target in &resolved.targets {
        values.push(read_target(target)?);
    }
    check_consistency(&resolved.targets, &values, plan, next)?;
    if loaded.config.version.write_version {
        for (path, rules) in group_by_path(&resolved.lockfiles, |rule| &rule.path) {
            let Some(first) = rules.first() else {
                continue;
            };
            let relative = first.relative.clone();
            let mut text = read_lockfile(&path, &relative)?;
            for rule in rules {
                text = apply_lockfile_edit(&text, rule, next)?;
            }
        }
    }
    if plan.steps.contains(&Step::Tag) {
        check_existing_tag(repository, plan)?;
    }
    let owned = owned_paths(loaded, package, &resolved);
    let needs_git = plan
        .steps
        .iter()
        .any(|step| matches!(step, Step::Commit | Step::Tag));
    if needs_git {
        check_dirty(repository, &owned, report)?;
    }
    let changelog = if plan.steps.contains(&Step::Changelog) {
        Some(prepare_changelog(repository, loaded, package, plan, next)?)
    } else {
        None
    };
    let staged = staged_paths(&resolved, changelog.as_ref(), loaded);
    let mut commit = None;
    let mut tag = None;
    if needs_git {
        let writer = writer.ok_or_else(repository_not_opened)?;
        check_head(writer, plan)?;
        if plan.steps.contains(&Step::Commit) {
            commit = Some(prepare_commit(writer)?);
            check_staged(writer, &owned)?;
        }
        if plan.steps.contains(&Step::Tag) {
            tag = Some(prepare_tag(writer)?);
        }
    }
    Ok(Validated {
        resolved,
        changelog,
        staged,
        commit,
        tag,
    })
}

fn resolve(loaded: &LoadedConfig, package: &ResolvedPackage) -> Result<Resolved, Error> {
    let root = loaded.root.as_path();

    let mut targets = Vec::with_capacity(package.files.len());
    for file in &package.files {
        let key = file
            .key
            .as_deref()
            .map(|text| {
                Key::parse(text).ok_or_else(|| {
                    Error::Config(format!(
                        "`{}`: `{text}` is not a valid target key",
                        file.path.display()
                    ))
                })
            })
            .transpose()?;
        targets.push(TargetFile {
            path: root.join(&file.path),
            relative: file.path.clone(),
            format: file.format,
            key,
            regex: file.regex.clone(),
        });
    }

    let mut lockfiles = Vec::with_capacity(package.lockfiles.len());
    for rule in &package.lockfiles {
        let relative = rule.path.clone();
        let directory = relative.parent().unwrap_or_else(|| Path::new(""));
        let package_path = package.path.strip_prefix(directory).map_err(|_| {
            Error::Config(format!(
                "`{}`: package path `{}` is not inside the lockfile directory `{}`",
                relative.display(),
                package.path.display(),
                directory.display()
            ))
        })?;
        let path_text = slash(package_path);
        let key_text = rule
            .key
            .replace(PACKAGE_PLACEHOLDER, &package.name)
            .replace(PATH_PLACEHOLDER, &path_text);
        let key = Key::parse(&key_text).ok_or_else(|| {
            Error::Config(format!(
                "`{}`: `{key_text}` is not a valid lockfile key",
                relative.display()
            ))
        })?;
        let r#where = rule
            .r#where
            .iter()
            .map(|(field, value)| {
                (
                    field.clone(),
                    value
                        .replace(PACKAGE_PLACEHOLDER, &package.name)
                        .replace(PATH_PLACEHOLDER, &path_text),
                )
            })
            .collect();
        lockfiles.push(LockfileTarget {
            path: root.join(&relative),
            relative,
            format: rule.format,
            key,
            r#where,
            absent: rule.absent.clone(),
        });
    }

    Ok(Resolved { targets, lockfiles })
}

fn read_target(target: &TargetFile) -> Result<Version, Error> {
    let text = read_text(&target.path, &target.relative)?;
    match target.format {
        TargetFormat::Toml => {
            let document = parse_toml(&text, &target.relative)?;
            let key = target_key(target)?;
            let item = resolve_toml(document.as_item(), target)?;
            let value = item.as_str().ok_or_else(|| {
                Error::Repository(format!(
                    "`{}`: `{}` does not hold a string",
                    target.relative.display(),
                    key.as_str()
                ))
            })?;
            parse_version(value, target)
        }
        TargetFormat::Json => {
            let document = parse_json(&text, &target.relative)?;
            let key = target_key(target)?;
            let value = resolve_json(&document, target)?.as_str().ok_or_else(|| {
                Error::Repository(format!(
                    "`{}`: `{}` is missing or does not hold a string",
                    target.relative.display(),
                    key.as_str()
                ))
            })?;
            parse_version(value, target)
        }
        TargetFormat::Regex => {
            let compiled = compile_regex(target)?;
            let captured = single_capture(&compiled, &text, target)?;
            parse_version(captured, target)
        }
    }
}

fn target_key(target: &TargetFile) -> Result<&Key, Error> {
    target
        .key
        .as_ref()
        .ok_or_else(|| Error::Repository(format!("`{}` has no key", target.relative.display())))
}

fn missing_key(target: &TargetFile, key: &Key) -> Error {
    Error::Repository(format!(
        "`{}` has no key `{}`",
        target.relative.display(),
        key.as_str()
    ))
}

fn several_entries(target: &TargetFile, key: &Key, count: usize) -> Error {
    Error::Repository(format!(
        "`{}` matches {count} entries for `{}`; expected 1",
        target.relative.display(),
        key.as_str()
    ))
}

fn resolve_toml<'a>(item: &'a Item, target: &TargetFile) -> Result<&'a Item, Error> {
    let key = target_key(target)?;
    let mut current = item;
    for segment in key.segments() {
        let table = current
            .as_table_like()
            .ok_or_else(|| missing_key(target, key))?;
        current = match segment {
            KeySegment::Name(name) => table.get(name),
            KeySegment::Wildcard => {
                if table.len() > 1 {
                    return Err(several_entries(target, key, table.len()));
                }
                table.iter().next().map(|(_, item)| item)
            }
        }
        .ok_or_else(|| missing_key(target, key))?;
    }
    Ok(current)
}

fn resolve_json<'a>(
    value: &'a serde_json::Value,
    target: &TargetFile,
) -> Result<&'a serde_json::Value, Error> {
    let key = target_key(target)?;
    let mut current = value;
    for segment in key.segments() {
        let object = current
            .as_object()
            .ok_or_else(|| missing_key(target, key))?;
        current = match segment {
            KeySegment::Name(name) => object.get(name),
            KeySegment::Wildcard => {
                if object.len() > 1 {
                    return Err(several_entries(target, key, object.len()));
                }
                object.values().next()
            }
        }
        .ok_or_else(|| missing_key(target, key))?;
    }
    Ok(current)
}

fn check_consistency(
    targets: &[TargetFile],
    values: &[Version],
    plan: &Plan,
    next: &Version,
) -> Result<(), Error> {
    let (Some(current), Some(authoritative)) = (&plan.current, values.first()) else {
        return Ok(());
    };
    let authoritative_path = targets
        .first()
        .map(|target| target.relative.display().to_string())
        .unwrap_or_default();
    let tag_label = format!(
        "latest tag {}",
        plan.current_tag.as_deref().unwrap_or_default()
    );
    for (index, (target, value)) in targets.iter().zip(values).enumerate() {
        let at_next = value.cmp_precedence(next).is_eq();
        let at_current = value.cmp_precedence(current).is_eq();
        if index == 0 {
            if at_next || at_current {
                continue;
            }
            return Err(Error::Repository(format!(
                "`{}` holds {value}; expected {current} ({tag_label}) or {next} (next)",
                target.relative.display()
            )));
        }
        if at_next || at_current || value.cmp_precedence(authoritative).is_eq() {
            continue;
        }
        return Err(Error::Repository(format!(
            "`{}` holds {value}; expected {authoritative} (from `{authoritative_path}`), {current} ({tag_label}), or {next} (next)",
            target.relative.display()
        )));
    }
    Ok(())
}

fn prepare_changelog(
    repository: &Repository,
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    plan: &Plan,
    next: &Version,
) -> Result<ChangelogPlan, Error> {
    let relative = changelog_path(package);
    let path = loaded.root.join(&relative);
    let existing = match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(source) if source.kind() == ErrorKind::NotFound => None,
        Err(source) => {
            return Err(Error::Environment(format!(
                "failed to read `{}`: {source}",
                relative.display()
            )));
        }
    };
    let rendered =
        fschangelog::release_section(repository, package, &loaded.config, next, &plan.date)
            .map_err(|error| crate::plan::history_error(&error))?;
    Ok(ChangelogPlan {
        path,
        relative,
        existing,
        fragment: rendered.text,
        linked: rendered.linked,
    })
}

fn open_writer(root: &Path) -> Result<gix::Repository, Error> {
    gix::open(root)
        .map_err(|error| Error::Environment(format!("failed to open the repository: {error}")))
}

fn git_error(error: &gix::Error) -> Error {
    Error::Environment(format!("git error: {error}"))
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

fn repository_not_opened() -> Error {
    Error::Environment("the release repository was not opened".to_owned())
}

fn check_head(writer: &gix::Repository, plan: &Plan) -> Result<(), Error> {
    let planned = gix::ObjectId::from_hex(plan.head.as_bytes()).map_err(|error| {
        Error::Repository(format!("invalid planned HEAD `{}`: {error}", plan.head))
    })?;
    let head = writer
        .head_id()
        .map_err(|error| git_error(&error))?
        .detach();
    if head == planned {
        return Ok(());
    }
    Err(Error::Repository(format!(
        "HEAD moved from {} to {}; rerun the release",
        short(&plan.head),
        short(&head.to_string())
    )))
}

fn prepare_commit(writer: &gix::Repository) -> Result<CommitIdentity, Error> {
    let author = writer
        .author()
        .transpose()
        .map_err(|error| git_error(&error))?
        .ok_or_else(missing_identity)?
        .into();
    let committer = writer
        .committer()
        .transpose()
        .map_err(|error| git_error(&error))?
        .ok_or_else(missing_identity)?
        .into();
    let signing = writer
        .commit_signing_options_if_enabled()
        .map_err(|error| {
            Error::Environment(format!(
                "failed to resolve the commit signing configuration: {error}"
            ))
        })?;
    Ok(CommitIdentity {
        author,
        committer,
        signing,
    })
}

fn prepare_tag(writer: &gix::Repository) -> Result<TagIdentity, Error> {
    let tagger = writer
        .committer()
        .transpose()
        .map_err(|error| git_error(&error))?
        .ok_or_else(missing_identity)?
        .into();
    let signing = if tag_signing(writer) {
        Some(writer.commit_signing_options().map_err(|error| {
            Error::Environment(format!(
                "failed to resolve the tag signing configuration: {error}"
            ))
        })?)
    } else {
        None
    };
    Ok(TagIdentity { tagger, signing })
}

fn missing_identity() -> Error {
    Error::Environment("no git identity; set user.name and user.email".to_owned())
}

fn check_existing_tag(repository: &Repository, plan: &Plan) -> Result<(), Error> {
    let Some(tag) = plan.tag.as_ref() else {
        return Ok(());
    };
    let tags = repository
        .tags()
        .map_err(|error| crate::plan::history_error(&error))?;
    if let Some(existing) = tags.iter().find(|existing| &existing.name == tag) {
        return Err(Error::Repository(format!(
            "tag `{tag}` already exists at {}; delete it or release another version",
            short(&existing.commit)
        )));
    }
    Ok(())
}

fn check_dirty(
    repository: &Repository,
    owned: &BTreeSet<String>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    let dirty = repository
        .dirty_paths()
        .map_err(|error| crate::plan::history_error(&error))?;
    let mut outside = Vec::new();
    for path in dirty {
        let key = slash(&path);
        if owned.contains(&key) {
            report(&format!(
                "note: {key} has uncommitted changes (release-owned)"
            ));
        } else {
            outside.push(key);
        }
    }
    if outside.is_empty() {
        return Ok(());
    }
    Err(Error::Repository(format!(
        "uncommitted changes outside the release paths: {}",
        outside.join(", ")
    )))
}

fn owned_paths(
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    resolved: &Resolved,
) -> BTreeSet<String> {
    let mut owned: BTreeSet<String> = resolved
        .targets
        .iter()
        .map(|target| slash(&target.relative))
        .collect();
    if loaded.config.version.write_version {
        for rule in &resolved.lockfiles {
            owned.insert(slash(&rule.relative));
        }
    }
    owned.insert(slash(&changelog_path(package)));
    owned
}

fn changelog_path(package: &ResolvedPackage) -> PathBuf {
    package
        .changelog
        .clone()
        .unwrap_or_else(|| package.path.join("CHANGELOG.md"))
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn release_subject(plan: &Plan) -> Result<String, Error> {
    let next = next_version(plan)?;
    Ok(plan.current.as_ref().map_or_else(
        || format!("{} {next}", plan.package),
        |current| format!("chore(release): {} {current} -> {next}", plan.package),
    ))
}

fn run_commit(
    validated: &Validated,
    context: &Context<'_>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    let writer = writer(context)?;
    let identity = validated
        .commit
        .as_ref()
        .ok_or_else(|| Error::Repository("no release commit to create".to_owned()))?;
    let head = writer
        .head_id()
        .map_err(|error| git_error(&error))?
        .detach();
    let subject = release_subject(context.plan)?;
    let commit = writer
        .find_commit(head)
        .map_err(|error| git_error(&error))?;
    let tree = commit
        .tree_id()
        .map_err(|error| git_error(&error))?
        .detach();
    let message = commit.message_raw().map_err(|error| git_error(&error))?;
    if message.trim_end() == gix::bstr::BStr::new(&subject) {
        if !context.plan.dry_run {
            refresh_index(writer, tree)?;
        }
        report(&format!(
            "note: {} is already the release commit",
            short(&context.plan.head)
        ));
        return Ok(());
    }
    if context.plan.dry_run {
        report(&format!("would commit {subject}"));
        return Ok(());
    }
    let tree = build_tree(writer, context.root, &tree, &validated.staged)?;
    let id = write_commit(writer, tree, head, &subject, identity)?;
    refresh_index(writer, tree)?;
    report(&format!("committed {}", short(&id)));
    Ok(())
}

fn staged_paths(
    resolved: &Resolved,
    changelog: Option<&ChangelogPlan>,
    loaded: &LoadedConfig,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if loaded.config.version.write_version {
        paths.extend(
            resolved
                .targets
                .iter()
                .map(|target| target.relative.clone()),
        );
        paths.extend(resolved.lockfiles.iter().map(|rule| rule.relative.clone()));
    }
    if let Some(changelog) = changelog {
        paths.push(changelog.relative.clone());
    }
    paths.sort();
    paths.dedup();
    paths
}

fn build_tree(
    writer: &gix::Repository,
    root: &Path,
    head_tree: &gix::ObjectId,
    paths: &[PathBuf],
) -> Result<gix::ObjectId, Error> {
    let tree = writer
        .find_tree(*head_tree)
        .map_err(|error| git_error(&error))?;
    let mut editor = tree.edit().map_err(|error| git_error(&error))?;
    for path in paths {
        let key = slash(path);
        let absolute = root.join(path);
        let kind = tree
            .lookup_entry_by_path(key.as_str())
            .map_err(|error| git_error(&error))?
            .map_or(gix::objs::tree::EntryKind::Blob, |entry| {
                entry.mode().kind()
            });
        let contents = if kind == gix::objs::tree::EntryKind::Link {
            fs::read_link(&absolute)
                .map(|target| target.to_string_lossy().replace('\\', "/").into_bytes())
        } else {
            fs::read(&absolute)
        };
        match contents {
            Ok(bytes) => {
                let blob = writer
                    .write_blob(bytes)
                    .map_err(|error| git_error(&error))?
                    .detach();
                editor
                    .upsert(key.as_str(), kind, blob)
                    .map_err(|error| git_error(&error))?;
            }
            Err(source) if source.kind() == ErrorKind::NotFound => {
                editor
                    .remove(key.as_str())
                    .map_err(|error| git_error(&error))?;
            }
            Err(source) => {
                return Err(Error::Environment(format!(
                    "failed to read `{key}`: {source}"
                )));
            }
        }
    }
    Ok(editor.write().map_err(|error| git_error(&error))?.detach())
}

fn write_commit(
    writer: &gix::Repository,
    tree: gix::ObjectId,
    head: gix::ObjectId,
    subject: &str,
    identity: &CommitIdentity,
) -> Result<String, Error> {
    let commit = gix::objs::Commit {
        tree,
        parents: vec![head].into(),
        author: identity.author.clone(),
        committer: identity.committer.clone(),
        encoding: None,
        message: format!("{subject}\n").into(),
        extra_headers: Vec::new(),
    };
    let commit = match &identity.signing {
        Some(options) => commit.sign(options.clone()).map_err(|error| {
            Error::Environment(format!("failed to sign the release commit: {error}"))
        })?,
        None => commit,
    };
    let id = writer
        .write_object(&commit)
        .map_err(|error| git_error(&error))?
        .detach();
    let name = gix::refs::FullName::try_from("HEAD")
        .map_err(|error| Error::Environment(format!("invalid reference name: {error}")))?;
    let edit = gix::refs::transaction::RefEdit::update(
        name,
        id,
        PreviousValue::MustExistAndMatch(gix::refs::Target::Object(head)),
        gix::reference::log::message("commit", gix::bstr::BStr::new(subject), 1),
    )
    .with_deref(true);
    writer
        .edit_references([edit])
        .map_err(|error| git_error(&error))?;
    Ok(id.to_string())
}

fn refresh_index(writer: &gix::Repository, tree: gix::ObjectId) -> Result<(), Error> {
    let mut index = writer
        .index_from_tree(&tree)
        .map_err(|error| git_error(&error))?;
    index.remove_tree();
    index
        .write(gix::index::write::Options::default())
        .map_err(|error| git_error(&error))?;
    Ok(())
}

fn check_staged(writer: &gix::Repository, owned: &BTreeSet<String>) -> Result<(), Error> {
    let Some(index) = writer.try_index().map_err(|error| git_error(&error))? else {
        return Ok(());
    };
    let head = writer
        .index_from_tree(&writer.head_tree().map_err(|error| git_error(&error))?.id)
        .map_err(|error| git_error(&error))?;
    let before = entries_map(&head);
    let after = entries_map(&index);
    let mut outside: BTreeSet<&String> = BTreeSet::new();
    for (path, entry) in &after {
        if before.get(path) != Some(entry) && !owned.contains(path) {
            outside.insert(path);
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) && !owned.contains(path) {
            outside.insert(path);
        }
    }
    if outside.is_empty() {
        return Ok(());
    }
    Err(Error::Repository(format!(
        "staged changes outside the release paths: {}",
        outside
            .into_iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    )))
}

fn entries_map(
    file: &gix::index::File,
) -> BTreeMap<String, (gix::ObjectId, gix::index::entry::Mode)> {
    file.entries()
        .iter()
        .map(|entry| (entry.path(file).to_string(), (entry.id, entry.mode)))
        .collect()
}

fn run_tag(
    validated: &Validated,
    context: &Context<'_>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    let writer = writer(context)?;
    let identity = validated
        .tag
        .as_ref()
        .ok_or_else(|| Error::Repository("no release tag to create".to_owned()))?;
    let name = context
        .plan
        .tag
        .as_ref()
        .ok_or_else(|| Error::Repository("no release tag to create".to_owned()))?;
    let next = next_version(context.plan)?;
    if context.plan.dry_run {
        report(&format!("would tag {name}"));
        return Ok(());
    }
    let target = writer
        .head_id()
        .map_err(|error| git_error(&error))?
        .detach();
    let tag = gix::objs::Tag {
        target,
        target_kind: gix::objs::Kind::Commit,
        name: name.as_str().into(),
        tagger: Some(identity.tagger.clone()),
        message: format!("{} {next}\n", context.plan.package).into(),
        signature: None,
    };
    let tag = match &identity.signing {
        Some(options) => tag.sign(options.clone()).map_err(|error| {
            Error::Environment(format!("failed to sign the release tag: {error}"))
        })?,
        None => tag,
    };
    let id = writer
        .write_object(&tag)
        .map_err(|error| git_error(&error))?
        .detach();
    writer
        .tag_reference(name.as_str(), id, PreviousValue::MustNotExist)
        .map_err(|error| git_error(&error))?;
    report(&format!("tagged {name}"));
    Ok(())
}

fn tag_signing(writer: &gix::Repository) -> bool {
    writer
        .config_snapshot()
        .boolean("tag.gpgSign")
        .unwrap_or(false)
}

fn run_version(
    resolved: &Resolved,
    loaded: &LoadedConfig,
    context: &Context<'_>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    if !loaded.config.version.write_version {
        return Ok(());
    }
    let next = next_version(context.plan)?;
    for (path, targets) in group_by_path(&resolved.targets, |target| &target.path) {
        let Some(first) = targets.first() else {
            continue;
        };
        let relative = first.relative.clone();
        let original = read_text(&path, &relative)?;
        let mut updated = original.clone();
        for target in targets {
            updated = apply_edit(&updated, target, next)?;
        }
        write_changed(&path, &relative, &original, &updated, context, report)?;
    }
    write_lockfiles(resolved, context, report)?;
    Ok(())
}

fn write_lockfiles(
    resolved: &Resolved,
    context: &Context<'_>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    let next = next_version(context.plan)?;
    for (path, rules) in group_by_path(&resolved.lockfiles, |rule| &rule.path) {
        let Some(first) = rules.first() else {
            continue;
        };
        let relative = first.relative.clone();
        let original = read_lockfile(&path, &relative)?;
        let mut updated = original.clone();
        for rule in rules {
            updated = apply_lockfile_edit(&updated, rule, next)?;
        }
        write_changed(&path, &relative, &original, &updated, context, report)?;
    }
    Ok(())
}

fn group_by_path<'a, T>(items: &'a [T], path: impl Fn(&T) -> &Path) -> Vec<(PathBuf, Vec<&'a T>)> {
    let mut groups: Vec<(PathBuf, Vec<&'a T>)> = Vec::new();
    for item in items {
        let item_path = path(item);
        if let Some((_, group)) = groups
            .iter_mut()
            .find(|(group_path, _)| group_path == item_path)
        {
            group.push(item);
        } else {
            groups.push((item_path.to_path_buf(), vec![item]));
        }
    }
    groups
}

fn read_lockfile(path: &Path, relative: &Path) -> Result<String, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(source) if source.kind() == ErrorKind::NotFound => Err(Error::Repository(format!(
            "lockfile `{}` does not exist",
            relative.display()
        ))),
        Err(source) => Err(Error::Environment(format!(
            "failed to read `{}`: {source}",
            relative.display()
        ))),
    }
}

fn apply_lockfile_edit(text: &str, rule: &LockfileTarget, next: &Version) -> Result<String, Error> {
    match rule.format {
        TargetFormat::Toml => {
            let mut document = parse_toml(text, &rule.relative)?;
            set_lockfile_toml(&mut document, rule, next)?;
            Ok(document.to_string())
        }
        TargetFormat::Json => {
            let mut document = parse_json(text, &rule.relative)?;
            set_lockfile_json(&mut document, rule, next)?;
            let mut updated = serde_json::to_string_pretty(&document).map_err(|error| {
                Error::Environment(format!(
                    "failed to serialize `{}`: {error}",
                    rule.relative.display()
                ))
            })?;
            updated.push('\n');
            Ok(updated)
        }
        TargetFormat::Regex => Err(Error::Config(format!(
            "`{}`: lockfile format must be `toml` or `json`",
            rule.relative.display()
        ))),
    }
}

fn set_lockfile_toml(
    document: &mut DocumentMut,
    rule: &LockfileTarget,
    next: &Version,
) -> Result<(), Error> {
    let (field, path) = lockfile_path_toml(document.as_item(), rule)?;
    let table =
        toml_object_mut(document.as_item_mut(), &path).ok_or_else(|| no_lockfile_entry(rule))?;
    let mut value = toml_edit::Value::from(next.to_string());
    if let Some(old) = table.get(&field).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    table.insert(&field, Item::Value(value));
    Ok(())
}

fn lockfile_path_toml(
    item: &Item,
    rule: &LockfileTarget,
) -> Result<(String, Vec<TomlStep>), Error> {
    let (field, parents) = lockfile_field(rule)?;
    let candidates: Vec<(Vec<TomlStep>, &dyn TableLike)> = toml_candidates(item, parents)
        .into_iter()
        .filter(|(_, candidate)| toml_matches(*candidate, rule))
        .collect();
    match candidates.len() {
        0 => Err(no_lockfile_entry(rule)),
        1 => candidates
            .into_iter()
            .next()
            .map(|(path, _)| (field, path))
            .ok_or_else(|| no_lockfile_entry(rule)),
        count => Err(several_lockfile_entries(rule, count)),
    }
}

#[derive(Clone)]
enum TomlStep {
    Key(String),
    Index(usize),
}

enum TomlNode<'a> {
    Table(&'a dyn TableLike),
    Array(&'a ArrayOfTables),
}

fn toml_candidates<'a>(
    item: &'a Item,
    segments: &[KeySegment],
) -> Vec<(Vec<TomlStep>, &'a dyn TableLike)> {
    let Some(root) = item.as_table_like() else {
        return Vec::new();
    };
    let mut current: Vec<(Vec<TomlStep>, TomlNode<'a>)> = vec![(Vec::new(), TomlNode::Table(root))];
    for segment in segments {
        let mut next = Vec::new();
        for (path, node) in current {
            match (segment, node) {
                (KeySegment::Name(name), TomlNode::Table(table)) => {
                    if let Some(child) = table.get(name) {
                        let mut path = path;
                        path.push(TomlStep::Key(name.clone()));
                        push_toml_node(&mut next, path, child);
                    }
                }
                (KeySegment::Wildcard, TomlNode::Table(table)) => {
                    for (name, child) in table.iter() {
                        let mut path = path.clone();
                        path.push(TomlStep::Key(name.to_owned()));
                        push_toml_node(&mut next, path, child);
                    }
                }
                (KeySegment::Wildcard, TomlNode::Array(array)) => {
                    for (index, table) in array.iter().enumerate() {
                        let mut path = path.clone();
                        path.push(TomlStep::Index(index));
                        next.push((path, TomlNode::Table(table)));
                    }
                }
                (KeySegment::Name(_), TomlNode::Array(_)) => {}
            }
        }
        current = next;
    }
    current
        .into_iter()
        .filter_map(|(path, node)| match node {
            TomlNode::Table(table) => Some((path, table)),
            TomlNode::Array(_) => None,
        })
        .collect()
}

fn push_toml_node<'a>(
    next: &mut Vec<(Vec<TomlStep>, TomlNode<'a>)>,
    path: Vec<TomlStep>,
    child: &'a Item,
) {
    if let Some(table) = child.as_table_like() {
        next.push((path, TomlNode::Table(table)));
    } else if let Some(array) = child.as_array_of_tables() {
        next.push((path, TomlNode::Array(array)));
    }
}

fn toml_object_mut<'a>(item: &'a mut Item, path: &[TomlStep]) -> Option<&'a mut dyn TableLike> {
    let Some((first, rest)) = path.split_first() else {
        return item.as_table_like_mut();
    };
    match first {
        TomlStep::Key(name) => toml_object_mut(item.as_table_like_mut()?.get_mut(name)?, rest),
        TomlStep::Index(position) => {
            let table = item.as_array_of_tables_mut()?.get_mut(*position)?;
            toml_table_mut(table, rest)
        }
    }
}

fn toml_table_mut<'a>(table: &'a mut Table, path: &[TomlStep]) -> Option<&'a mut dyn TableLike> {
    let Some((first, rest)) = path.split_first() else {
        return Some(table);
    };
    match first {
        TomlStep::Key(name) => toml_object_mut(table.get_mut(name)?, rest),
        TomlStep::Index(_) => None,
    }
}

fn toml_matches(table: &dyn TableLike, rule: &LockfileTarget) -> bool {
    rule.r#where
        .iter()
        .all(|(field, value)| table.get(field).and_then(Item::as_str) == Some(value.as_str()))
        && rule.absent.iter().all(|field| table.get(field).is_none())
}

fn set_lockfile_json(
    document: &mut serde_json::Value,
    rule: &LockfileTarget,
    next: &Version,
) -> Result<(), Error> {
    let (field, path) = lockfile_path_json(document, rule)?;
    let mut current = document;
    for name in &path {
        current = current
            .as_object_mut()
            .and_then(|object| object.get_mut(name))
            .ok_or_else(|| no_lockfile_entry(rule))?;
    }
    let object = current
        .as_object_mut()
        .ok_or_else(|| no_lockfile_entry(rule))?;
    object.insert(field, serde_json::Value::String(next.to_string()));
    Ok(())
}

fn lockfile_path_json(
    value: &serde_json::Value,
    rule: &LockfileTarget,
) -> Result<(String, Vec<String>), Error> {
    let (field, parents) = lockfile_field(rule)?;
    let candidates: Vec<(Vec<String>, &serde_json::Value)> = json_candidates(value, parents)
        .into_iter()
        .filter(|(_, candidate)| json_matches(candidate, rule))
        .collect();
    match candidates.len() {
        0 => Err(no_lockfile_entry(rule)),
        1 => candidates
            .into_iter()
            .next()
            .map(|(path, _)| (field, path))
            .ok_or_else(|| no_lockfile_entry(rule)),
        count => Err(several_lockfile_entries(rule, count)),
    }
}

fn json_candidates<'a>(
    value: &'a serde_json::Value,
    segments: &[KeySegment],
) -> Vec<(Vec<String>, &'a serde_json::Value)> {
    let mut current = vec![(Vec::new(), value)];
    for segment in segments {
        let mut next = Vec::new();
        for (path, value) in current {
            let Some(object) = value.as_object() else {
                continue;
            };
            match segment {
                KeySegment::Name(name) => {
                    if let Some(child) = object.get(name) {
                        let mut path = path;
                        path.push(name.clone());
                        next.push((path, child));
                    }
                }
                KeySegment::Wildcard => {
                    for (name, child) in object {
                        let mut path = path.clone();
                        path.push(name.clone());
                        next.push((path, child));
                    }
                }
            }
        }
        current = next;
    }
    current
}

fn json_matches(value: &serde_json::Value, rule: &LockfileTarget) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    rule.r#where.iter().all(|(field, expected)| {
        object.get(field).and_then(serde_json::Value::as_str) == Some(expected.as_str())
    }) && rule.absent.iter().all(|field| !object.contains_key(field))
}

fn lockfile_field(rule: &LockfileTarget) -> Result<(String, &[KeySegment]), Error> {
    let key = &rule.key;
    let Some((last, parents)) = key.segments().split_last() else {
        return Err(Error::Config(format!("`{}` is empty", key.as_str())));
    };
    let KeySegment::Name(field) = last else {
        return Err(Error::Config(format!(
            "`{}` ends with a wildcard",
            key.as_str()
        )));
    };
    Ok((field.clone(), parents))
}

fn no_lockfile_entry(rule: &LockfileTarget) -> Error {
    Error::Repository(format!(
        "lockfile `{}` has no entry matching `{}`",
        rule.relative.display(),
        rule.key.as_str()
    ))
}

fn several_lockfile_entries(rule: &LockfileTarget, count: usize) -> Error {
    Error::Repository(format!(
        "lockfile `{}` matches {count} entries for `{}`; expected 1",
        rule.relative.display(),
        rule.key.as_str()
    ))
}

fn run_changelog(
    changelog: Option<&ChangelogPlan>,
    context: &Context<'_>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    let Some(changelog) = changelog else {
        return Ok(());
    };
    if !changelog.linked {
        report("note: no usable `origin` remote; links omitted");
    }
    if changelog.fragment.is_empty() {
        if context.verbose {
            report(&format!(
                "skip changelog: nothing to render in {}",
                changelog.relative.display()
            ));
        }
        return Ok(());
    }
    let version = next_version(context.plan)?.to_string();
    let updated = if let Some(existing) = &changelog.existing {
        let Some(updated) = insert(existing, &version, &changelog.fragment) else {
            report(&format!(
                "note: {} already has a section for {version}; left unchanged",
                changelog.relative.display()
            ));
            return Ok(());
        };
        updated
    } else {
        format!("{HEADER}{}", changelog.fragment)
    };
    if changelog.existing.as_deref() == Some(updated.as_str()) {
        if context.verbose {
            report(&format!(
                "skip changelog: {} is up to date",
                changelog.relative.display()
            ));
        }
        return Ok(());
    }
    write_changed(
        &changelog.path,
        &changelog.relative,
        changelog.existing.as_deref().unwrap_or_default(),
        &updated,
        context,
        report,
    )
}

fn insert(existing: &str, version: &str, fragment: &str) -> Option<String> {
    let lines = split_lines(existing);
    if lines
        .iter()
        .any(|line| heading_version(line).is_some_and(|found| found == version))
    {
        return None;
    }
    if let Some(start) = lines
        .iter()
        .position(|line| heading_version(line).as_deref() == Some("Unreleased"))
    {
        let body_start = start.saturating_add(1);
        let body_end = lines
            .get(body_start..)
            .and_then(|rest| rest.iter().position(|line| line.starts_with("## ")))
            .map_or(lines.len(), |offset| body_start.saturating_add(offset));
        let body = lines
            .get(body_start..body_end)
            .map_or_else(String::new, <[String]>::concat);
        let (heading, fragment_body) = fragment.split_once('\n').unwrap_or((fragment, ""));
        let body = if body.trim().is_empty() {
            fragment_body.to_owned()
        } else {
            body
        };
        let mut output = lines
            .get(..start)
            .map_or_else(String::new, <[String]>::concat);
        output.push_str(heading);
        output.push('\n');
        output.push_str(&body);
        if !body.ends_with('\n') {
            output.push('\n');
        }
        if let Some(rest) = lines.get(body_end..) {
            separate(&mut output);
            output.push_str(&rest.concat());
        }
        return Some(output);
    }
    if let Some(index) = lines.iter().position(|line| line.starts_with("## [")) {
        let mut output = lines
            .get(..index)
            .map_or_else(String::new, <[String]>::concat);
        separate(&mut output);
        output.push_str(fragment);
        if !fragment.ends_with('\n') {
            output.push('\n');
        }
        if let Some(rest) = lines.get(index..) {
            separate(&mut output);
            output.push_str(&rest.concat());
        }
        return Some(output);
    }
    let mut output = existing.to_owned();
    if output.is_empty() {
        output.push_str(HEADER);
    } else {
        separate(&mut output);
    }
    output.push_str(fragment);
    if !fragment.ends_with('\n') {
        output.push('\n');
    }
    Some(output)
}

fn separate(output: &mut String) {
    if output.ends_with("\n\n") || output.is_empty() {
        return;
    }
    if output.ends_with('\n') {
        output.push('\n');
    } else {
        output.push_str("\n\n");
    }
}

fn split_lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_owned).collect()
}

fn heading_version(line: &str) -> Option<String> {
    let rest = line
        .trim_end_matches(['\r', '\n'])
        .strip_prefix("## ")?
        .trim_start();
    let label = rest
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']').map(|(label, _)| label))
        .unwrap_or_else(|| rest.split_whitespace().next().unwrap_or_default());
    let label = label.strip_prefix('v').unwrap_or(label);
    (!label.is_empty()).then(|| label.to_owned())
}

fn apply_edit(text: &str, target: &TargetFile, next: &Version) -> Result<String, Error> {
    match target.format {
        TargetFormat::Toml => {
            let mut document = parse_toml(text, &target.relative)?;
            let item = resolve_toml_mut(document.as_item_mut(), target)?;
            let mut value = toml_edit::Value::from(next.to_string());
            if let Some(old) = item.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            *item = Item::Value(value);
            Ok(document.to_string())
        }
        TargetFormat::Json => {
            let mut document = parse_json(text, &target.relative)?;
            set_json(&mut document, next, target)?;
            let mut updated = serde_json::to_string_pretty(&document).map_err(|error| {
                Error::Environment(format!(
                    "failed to serialize `{}`: {error}",
                    target.relative.display()
                ))
            })?;
            updated.push('\n');
            Ok(updated)
        }
        TargetFormat::Regex => {
            let compiled = compile_regex(target)?;
            let mut matches = compiled.captures_iter(text);
            let Some(captures) = matches.next() else {
                return Err(Error::Environment(format!(
                    "`{}` no longer matches its pattern",
                    target.relative.display()
                )));
            };
            if matches.next().is_some() {
                return Err(Error::Environment(format!(
                    "`{}` matches its pattern more than once",
                    target.relative.display()
                )));
            }
            let range = captures
                .get(1)
                .ok_or_else(|| {
                    Error::Environment(format!(
                        "`{}` lost its capture group",
                        target.relative.display()
                    ))
                })?
                .range();
            let mut updated = text.to_owned();
            updated.replace_range(range, &next.to_string());
            Ok(updated)
        }
    }
}

fn write_changed(
    path: &Path,
    relative: &Path,
    original: &str,
    updated: &str,
    context: &Context<'_>,
    report: Reporter<'_>,
) -> Result<(), Error> {
    if original == updated {
        if context.verbose {
            report(&format!(
                "skip version: {} is up to date",
                relative.display()
            ));
        }
        return Ok(());
    }
    if context.plan.dry_run {
        report(&format!("would write {}", relative.display()));
        return Ok(());
    }
    write_atomic(path, updated)?;
    report(&format!("wrote {}", relative.display()));
    Ok(())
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

fn next_version(plan: &Plan) -> Result<&Version, Error> {
    plan.next
        .as_ref()
        .ok_or_else(|| Error::Repository("no release to apply".to_owned()))
}

fn parse_toml(text: &str, relative: &Path) -> Result<DocumentMut, Error> {
    text.parse::<DocumentMut>().map_err(|error| {
        Error::Repository(format!(
            "`{}` is not valid TOML: {error}",
            relative.display()
        ))
    })
}

fn parse_json(text: &str, relative: &Path) -> Result<serde_json::Value, Error> {
    serde_json::from_str(text).map_err(|error| {
        Error::Repository(format!(
            "`{}` is not valid JSON: {error}",
            relative.display()
        ))
    })
}

fn read_text(path: &Path, relative: &Path) -> Result<String, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(source) if source.kind() == ErrorKind::NotFound => Err(Error::Repository(format!(
            "target `{}` does not exist",
            relative.display()
        ))),
        Err(source) => Err(Error::Environment(format!(
            "failed to read `{}`: {source}",
            relative.display()
        ))),
    }
}

fn resolve_toml_mut<'a>(item: &'a mut Item, target: &TargetFile) -> Result<&'a mut Item, Error> {
    let key = target_key(target)?;
    let mut current = item;
    for segment in key.segments() {
        let table = current
            .as_table_like_mut()
            .ok_or_else(|| missing_key(target, key))?;
        current = match segment {
            KeySegment::Name(name) => table.get_mut(name),
            KeySegment::Wildcard => {
                if table.len() > 1 {
                    return Err(several_entries(target, key, table.len()));
                }
                table.iter_mut().next().map(|(_, item)| item)
            }
        }
        .ok_or_else(|| missing_key(target, key))?;
    }
    Ok(current)
}

pub(crate) fn lookup_json<'a>(
    value: &'a serde_json::Value,
    key: &str,
) -> Option<&'a serde_json::Value> {
    let mut segments = key.split('.');
    let mut value = value.as_object()?.get(segments.next()?)?;
    for segment in segments {
        value = value.as_object()?.get(segment)?;
    }
    Some(value)
}

fn set_json(
    value: &mut serde_json::Value,
    next: &Version,
    target: &TargetFile,
) -> Result<(), Error> {
    let key = target_key(target)?;
    let Some((last, parents)) = key.segments().split_last() else {
        return Err(Error::Environment(format!("`{}` is empty", key.as_str())));
    };
    let mut current = value;
    for segment in parents {
        let object = current.as_object_mut().ok_or_else(|| {
            Error::Environment(format!("`{}` does not address a JSON object", key.as_str()))
        })?;
        current = match segment {
            KeySegment::Name(name) => object.get_mut(name),
            KeySegment::Wildcard => {
                if object.len() > 1 {
                    return Err(several_entries(target, key, object.len()));
                }
                object.values_mut().next()
            }
        }
        .ok_or_else(|| Error::Environment(format!("`{}` is missing", key.as_str())))?;
    }
    let KeySegment::Name(name) = last else {
        return Err(Error::Environment(format!(
            "`{}` ends with a wildcard",
            key.as_str()
        )));
    };
    let object = current.as_object_mut().ok_or_else(|| {
        Error::Environment(format!("`{}` does not address a JSON object", key.as_str()))
    })?;
    object.insert(name.clone(), serde_json::Value::String(next.to_string()));
    Ok(())
}

fn compile_regex(target: &TargetFile) -> Result<Regex, Error> {
    let pattern = target.regex.as_deref().unwrap_or_default();
    Regex::new(pattern).map_err(|error| {
        Error::Config(format!(
            "`{}`: `{pattern}` is not a valid regular expression: {error}",
            target.relative.display()
        ))
    })
}

fn single_capture<'a>(regex: &Regex, text: &'a str, target: &TargetFile) -> Result<&'a str, Error> {
    let pattern = target.regex.as_deref().unwrap_or_default();
    let mut matches = regex.captures_iter(text);
    let Some(captures) = matches.next() else {
        return Err(Error::Repository(format!(
            "`{}` does not match `{pattern}`",
            target.relative.display()
        )));
    };
    if matches.next().is_some() {
        return Err(Error::Repository(format!(
            "`{}` matches `{pattern}` more than once; exactly one match is required",
            target.relative.display()
        )));
    }
    captures
        .get(1)
        .and_then(|capture| text.get(capture.range()))
        .ok_or_else(|| {
            Error::Repository(format!(
                "`{}` has no first capture in `{pattern}`",
                target.relative.display()
            ))
        })
}

fn parse_version(value: &str, target: &TargetFile) -> Result<Version, Error> {
    Version::parse(value).map_err(|_| {
        Error::Repository(format!(
            "`{}` holds `{value}`, which is not a version",
            target.relative.display()
        ))
    })
}

pub(crate) fn relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(path)
}
