//! Reports dependent packages whose requirement the next version would break.

use std::fs;
use std::path::Path;

use fsconventions::{LoadedConfig, ResolvedPackage};
use semver::{Version, VersionReq};
use toml_edit::{DocumentMut, Item, Table};

use crate::Plan;
use crate::apply::{Ecosystem, inherits_workspace, manifest_of, relative};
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
    let Ok(Some(manifest)) = manifest_of(&loaded.root, released) else {
        return report;
    };
    let name = match manifest_name(&manifest.0, manifest.1) {
        Ok(name) => name,
        Err(problem) => {
            report.notes.push(format!(
                "note: skipped {}: {problem}; dependents not checked",
                slashed(relative(&loaded.root, &manifest.0))
            ));
            return report;
        }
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
        if package.name != released.name {
            scan(
                loaded,
                package,
                &name,
                plan.current.as_ref(),
                next,
                &mut report,
            );
        }
    }
    report
}

fn scan(
    loaded: &LoadedConfig,
    package: &ResolvedPackage,
    released: &str,
    current: Option<&Version>,
    next: &Version,
    report: &mut Report,
) {
    let Some((manifest, ecosystem)) = manifest_of(&loaded.root, package).ok().flatten() else {
        return;
    };
    let mut scan = Scan {
        root: loaded.root.as_path(),
        dependent: &package.name,
        manifest: &manifest,
        relative: slashed(relative(&loaded.root, &manifest)),
        released,
        current,
        next,
        report,
    };
    let text = match fs::read_to_string(&manifest) {
        Ok(text) => text,
        Err(error) => {
            scan.skip(&error.to_string());
            return;
        }
    };
    match ecosystem {
        Ecosystem::Cargo => match text.parse::<DocumentMut>() {
            Ok(document) => scan.cargo(document.as_table()),
            Err(error) => scan.skip(&error.to_string()),
        },
        Ecosystem::Npm => match serde_json::from_str(&text) {
            Ok(value) => scan.npm(&value),
            Err(error) => scan.skip(&error.to_string()),
        },
    }
}

struct Scan<'a> {
    root: &'a Path,
    dependent: &'a str,
    manifest: &'a Path,
    relative: String,
    released: &'a str,
    current: Option<&'a Version>,
    next: &'a Version,
    report: &'a mut Report,
}

impl Scan<'_> {
    fn cargo(&mut self, table: &Table) {
        for entry in cargo_entries(table) {
            if entry.dependency != self.released && renamed_to(entry.item) != Some(self.released) {
                continue;
            }
            if let Some(requirement) = requirement_of(entry.item) {
                self.edge(&entry.field, requirement, None, Ecosystem::Cargo);
            } else if inherits_workspace(entry.item) {
                let directory = self.manifest.parent().unwrap_or(self.root);
                let inherited =
                    workspace_requirement(self.root, directory, &entry.dependency, self.released);
                match inherited {
                    Some((requirement, file)) => {
                        self.edge(&entry.field, &requirement, Some(file), Ecosystem::Cargo);
                    }
                    None => self.report.notes.push(format!(
                        "note: skipped {} `{}`: no workspace requirement for `{}`",
                        self.relative, entry.field, self.released
                    )),
                }
            }
        }
    }

    fn npm(&mut self, value: &serde_json::Value) {
        let Some(object) = value.as_object() else {
            self.skip("not a JSON object");
            return;
        };
        for field in [
            "dependencies",
            "devDependencies",
            "peerDependencies",
            "optionalDependencies",
        ] {
            let Some(entries) = object.get(field).and_then(serde_json::Value::as_object) else {
                continue;
            };
            let Some(requirement) = entries.get(self.released) else {
                continue;
            };
            let Some(requirement) = requirement.as_str() else {
                self.report.notes.push(format!(
                    "note: skipped {} `{field}.{}`: requirement is not a string",
                    self.relative, self.released
                ));
                continue;
            };
            self.edge(
                &format!("{field}.{}", self.released),
                requirement,
                None,
                Ecosystem::Npm,
            );
        }
    }

    fn edge(
        &mut self,
        field: &str,
        requirement: &str,
        requirement_file: Option<String>,
        ecosystem: Ecosystem,
    ) {
        match requirement_for(requirement, ecosystem)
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

    fn skip(&mut self, detail: &str) {
        self.report
            .notes
            .push(format!("note: skipped {}: {detail}", self.relative));
    }
}

fn requirement_for(requirement: &str, ecosystem: Ecosystem) -> Option<VersionReq> {
    if ecosystem == Ecosystem::Cargo {
        return VersionReq::parse(requirement).ok();
    }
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

fn manifest_name(path: &Path, ecosystem: Ecosystem) -> Result<String, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    match ecosystem {
        Ecosystem::Cargo => {
            let document = text
                .parse::<DocumentMut>()
                .map_err(|error| error.to_string())?;
            document
                .as_table()
                .get("package")
                .and_then(Item::as_table_like)
                .and_then(|package| package.get("name"))
                .and_then(Item::as_str)
                .map(str::to_owned)
                .ok_or_else(|| "has no `package.name`".to_owned())
        }
        Ecosystem::Npm => {
            let value: serde_json::Value =
                serde_json::from_str(&text).map_err(|error| error.to_string())?;
            value
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| "has no `name`".to_owned())
        }
    }
}

fn requirement_of(item: &Item) -> Option<&str> {
    item.as_str()
        .or_else(|| item.as_table_like()?.get("version")?.as_str())
}

fn renamed_to(item: &Item) -> Option<&str> {
    item.as_table_like()
        .and_then(|table| table.get("package"))
        .and_then(Item::as_str)
}

struct Entry<'a> {
    field: String,
    dependency: String,
    item: &'a Item,
}

fn cargo_entries(table: &Table) -> Vec<Entry<'_>> {
    let mut entries = Vec::new();
    for field in ["dependencies", "dev-dependencies", "build-dependencies"] {
        collect(table.get(field), field, &mut entries);
    }
    if let Some(workspace) = table.get("workspace").and_then(Item::as_table_like) {
        collect(
            workspace.get("dependencies"),
            "workspace.dependencies",
            &mut entries,
        );
    }
    if let Some(targets) = table.get("target").and_then(Item::as_table_like) {
        for (target, value) in targets.iter() {
            let Some(inner) = value.as_table_like() else {
                continue;
            };
            for field in ["dependencies", "dev-dependencies", "build-dependencies"] {
                collect(
                    inner.get(field),
                    &format!("target.{target}.{field}"),
                    &mut entries,
                );
            }
        }
    }
    entries
}

fn collect<'a>(table: Option<&'a Item>, prefix: &str, entries: &mut Vec<Entry<'a>>) {
    let Some(dependencies) = table.and_then(Item::as_table_like) else {
        return;
    };
    for (name, item) in dependencies.iter() {
        entries.push(Entry {
            field: format!("{prefix}.{name}"),
            dependency: name.to_owned(),
            item,
        });
    }
}

fn workspace_requirement(
    root: &Path,
    start: &Path,
    dependency: &str,
    released: &str,
) -> Option<(String, String)> {
    for ancestor in start
        .ancestors()
        .take_while(|ancestor| ancestor.starts_with(root))
    {
        let manifest = ancestor.join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        let Ok(document) = text.parse::<DocumentMut>() else {
            continue;
        };
        let Some(dependencies) = document
            .as_table()
            .get("workspace")
            .and_then(Item::as_table_like)
            .and_then(|workspace| workspace.get("dependencies"))
            .and_then(Item::as_table_like)
        else {
            continue;
        };
        let Some((_, item)) = dependencies.iter().find(|(name, item)| {
            *name == dependency || renamed_to(item).is_some_and(|name| name == released)
        }) else {
            continue;
        };
        let Some(requirement) = requirement_of(item) else {
            continue;
        };
        return Some((requirement.to_owned(), slashed(relative(root, &manifest))));
    }
    None
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
