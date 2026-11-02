//! Reports dependent packages whose requirement the next version would break.

use std::fs;
use std::path::Path;

use fsconventions::{Dependents, LoadedConfig, Requirement, ResolvedPackage};
use semver::{Version, VersionReq};
use serde_json::{Map, Value};

use crate::Plan;
use crate::apply::{lookup_json, relative};
use crate::plan::Dependent;

/// The dependent edges and the notes gathered while looking for them.
#[derive(Debug, Default)]
pub struct Report {
    /// Edges that admitted the current version and reject the next.
    pub dependents: Vec<Dependent>,
    /// Diagnostics for dependents that could not be read or understood.
    pub notes: Vec<String>,
}

/// Collects the dependent edges the next version would break.
///
/// The scan never fails: a dependent that cannot be read or parsed is skipped
/// and recorded in [`Report::notes`].
#[must_use]
pub fn dependents(loaded: &LoadedConfig, released: &ResolvedPackage, plan: &Plan) -> Report {
    let mut report = Report::default();
    let Some(next) = plan.next.as_ref() else {
        return report;
    };
    let Some(section) = released.dependents.as_ref() else {
        return report;
    };
    let relative = slashed(&section.manifest);
    let document = match read_document(&loaded.root.join(&section.manifest)) {
        Ok(document) => document,
        Err(problem) => {
            report.notes.push(format!(
                "note: skipped {relative}: {problem}; dependents not checked"
            ));
            return report;
        }
    };
    let Some(name) = lookup_json(&document, &section.name_key).and_then(Value::as_str) else {
        report.notes.push(format!(
            "note: skipped {relative}: no `{}`; dependents not checked",
            section.name_key
        ));
        return report;
    };
    let packages = match loaded.packages() {
        Ok(packages) => packages,
        Err(error) => {
            report
                .notes
                .push(format!("note: skipped dependents: {error}"));
            return report;
        }
    };
    for package in &packages {
        if package.name == released.name {
            continue;
        }
        let Some(section) = package.dependents.as_ref() else {
            continue;
        };
        scan(
            loaded,
            package,
            section,
            name,
            plan.current.as_ref(),
            next,
            &mut report,
        );
    }
    report
}

fn scan(
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    section: &Dependents,
    released: &str,
    current: Option<&Version>,
    next: &Version,
    report: &mut Report,
) {
    let manifest = loaded.root.join(&section.manifest);
    let relative = slashed(&section.manifest);
    let document = match read_document(&manifest) {
        Ok(document) => document,
        Err(problem) => {
            report
                .notes
                .push(format!("note: skipped {relative}: {problem}"));
            return;
        }
    };
    let Some(kind) = section.requirement else {
        return;
    };
    let mut tables = Vec::new();
    for path in &section.tables {
        let segments: Vec<&str> = path.split('.').collect();
        expand(&document, &segments, "", &mut tables);
    }
    let mut scan = Scan {
        root: &loaded.root,
        dependent: &package.name,
        manifest: &manifest,
        relative,
        section,
        kind,
        released,
        current,
        next,
        report,
    };
    for (table, entries) in tables {
        for (key, entry) in entries {
            if key != released && !scan.renamed(entry) {
                continue;
            }
            let field = joined(&table, key);
            if scan.inherits(entry) {
                match scan.workspace_requirement() {
                    Some((requirement, file)) => {
                        scan.edge(&field, &requirement, Some(file));
                    }
                    None => scan.report.notes.push(format!(
                        "note: skipped {} `{field}`: no workspace requirement for `{released}`",
                        scan.relative
                    )),
                }
            } else if let Some(value) = requirement_value(entry) {
                match value.as_str() {
                    Some(requirement) => scan.edge(&field, requirement, None),
                    None => scan.report.notes.push(format!(
                        "note: skipped {} `{field}`: requirement is not a string",
                        scan.relative
                    )),
                }
            }
        }
    }
}

struct Scan<'a> {
    root: &'a Path,
    dependent: &'a str,
    manifest: &'a Path,
    relative: String,
    section: &'a Dependents,
    kind: Requirement,
    released: &'a str,
    current: Option<&'a Version>,
    next: &'a Version,
    report: &'a mut Report,
}

impl Scan<'_> {
    fn renamed(&self, entry: &Value) -> bool {
        self.section
            .rename_key
            .as_ref()
            .and_then(|key| lookup_json(entry, key))
            .and_then(Value::as_str)
            == Some(self.released)
    }

    fn inherits(&self, entry: &Value) -> bool {
        self.section
            .workspace
            .as_ref()
            .and_then(|workspace| lookup_json(entry, &workspace.marker))
            .and_then(Value::as_bool)
            .is_some_and(|marker| marker)
    }

    fn workspace_requirement(&self) -> Option<(String, String)> {
        let workspace = self.section.workspace.as_ref()?;
        let file = self.manifest.file_name()?;
        let start = self.manifest.parent()?;
        for ancestor in start
            .ancestors()
            .take_while(|ancestor| ancestor.starts_with(self.root))
        {
            let manifest = ancestor.join(file);
            let Ok(document) = read_document(&manifest) else {
                continue;
            };
            let Some(entries) = lookup_json(&document, &workspace.table).and_then(Value::as_object)
            else {
                continue;
            };
            let Some((_, entry)) = entries
                .iter()
                .find(|(key, entry)| *key == self.released || self.renamed(entry))
            else {
                continue;
            };
            let requirement = requirement_of(entry)?;
            return Some((
                requirement.to_owned(),
                slashed(relative(self.root, &manifest)),
            ));
        }
        None
    }

    fn edge(&mut self, field: &str, requirement: &str, requirement_file: Option<String>) {
        match requirement_for(requirement, self.kind)
            .map(|requirement| rejects(&requirement, self.current, self.next))
        {
            Some(true) => self.report.dependents.push(Dependent {
                package: self.dependent.to_owned(),
                manifest: self.relative.clone(),
                field: field.to_owned(),
                requirement: requirement.to_owned(),
                requirement_file,
            }),
            Some(false) => {}
            None => self.report.notes.push(format!(
                "note: skipped {} `{field}`: cannot read requirement `{requirement}`",
                self.relative
            )),
        }
    }
}

fn read_document(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("toml") => {
            let value: toml::Value = text
                .parse()
                .map_err(|error: toml::de::Error| error.to_string())?;
            serde_json::to_value(value).map_err(|error| error.to_string())
        }
        Some("json") => serde_json::from_str(&text).map_err(|error| error.to_string()),
        _ => Err("must end in `.toml` or `.json`".to_owned()),
    }
}

fn requirement_value(entry: &Value) -> Option<&Value> {
    if entry.is_object() {
        entry.get("version")
    } else {
        Some(entry)
    }
}

fn requirement_of(entry: &Value) -> Option<&str> {
    requirement_value(entry)?.as_str()
}

fn expand<'a>(
    value: &'a Value,
    segments: &[&str],
    prefix: &str,
    tables: &mut Vec<(String, &'a Map<String, Value>)>,
) {
    let Some((first, rest)) = segments.split_first() else {
        if let Some(entries) = value.as_object() {
            tables.push((prefix.to_owned(), entries));
        }
        return;
    };
    let Some(object) = value.as_object() else {
        return;
    };
    if *first == "*" {
        for (key, child) in object {
            expand(child, rest, &joined(prefix, key), tables);
        }
    } else if let Some(child) = object.get(*first) {
        expand(child, rest, &joined(prefix, first), tables);
    }
}

fn joined(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
    }
}

fn requirement_for(requirement: &str, kind: Requirement) -> Option<VersionReq> {
    match kind {
        Requirement::Cargo => VersionReq::parse(requirement).ok(),
        Requirement::Npm => npm_requirement(requirement),
    }
}

fn npm_requirement(requirement: &str) -> Option<VersionReq> {
    if let Ok(exact) = Version::parse(requirement) {
        return VersionReq::parse(&format!("={exact}")).ok();
    }
    if let Some((major, minor)) = partial_version(requirement) {
        let next = minor.checked_add(1)?;
        return VersionReq::parse(&format!(">={major}.{minor}.0, <{major}.{next}.0")).ok();
    }
    VersionReq::parse(requirement).ok()
}

fn partial_version(requirement: &str) -> Option<(u64, u64)> {
    let mut parts = requirement.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((major, minor))
}

fn rejects(requirement: &VersionReq, current: Option<&Version>, next: &Version) -> bool {
    let admitted = current.is_none_or(|current| requirement.matches(current));
    admitted && !requirement.matches(next)
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
