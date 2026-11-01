//! Selects the history range for one package and renders its section.

use std::collections::HashSet;

use fsconventions::{Config, ResolvedPackage};
use semver::Version;

use crate::changelog::{Release, Rendered, sections};
use crate::history::{Error, Repository, Tag};

/// Renders the section for `package`: unreleased when `version` is `None`,
/// otherwise the release tagged with that version.
///
/// # Errors
///
/// Returns an error when the repository cannot be read or the requested
/// version is not tagged.
pub fn section(
    repository: &Repository,
    package: &ResolvedPackage,
    config: &Config,
    version: Option<&Version>,
) -> Result<Rendered, Error> {
    let base = repository.origin_base();
    let template = &config.version.tag_template;
    let tags = repository.tags()?;
    let candidates: Vec<(&Tag, Version)> = tags
        .iter()
        .filter_map(|tag| {
            tag_version(template, &package.name, &tag.name).map(|version| (tag, version))
        })
        .collect();

    let (mut release, tip, hidden) = if let Some(requested) = version {
        let Some((tag, _)) = candidates
            .iter()
            .find(|(_, candidate)| candidate == requested)
        else {
            return Err(Error::UnknownVersion(format!(
                "unknown version `{requested}`, no reachable tag matches `{template}`"
            )));
        };
        let reachable = repository.reachable_from(&tag.commit)?;
        let previous = previous_tag(&candidates, &reachable, Some(requested));
        let release = Release {
            version: Some(requested.to_string()),
            tag: Some(tag.name.clone()),
            previous_tag: previous.map(|tag| tag.name.clone()),
            date: Some(tag.date.clone()),
            sections: Vec::new(),
        };
        (
            release,
            tag.commit.clone(),
            previous.map(|tag| tag.commit.clone()),
        )
    } else {
        let tip = repository.head()?;
        let reachable = repository.reachable_from(&tip)?;
        let previous = previous_tag(&candidates, &reachable, None);
        let release = Release {
            version: None,
            tag: None,
            previous_tag: previous.map(|tag| tag.name.clone()),
            date: None,
            sections: Vec::new(),
        };
        (release, tip, previous.map(|tag| tag.commit.clone()))
    };

    let scope = (!package.path.as_os_str().is_empty()).then_some(package.path.as_path());
    let commits = repository.commits_between(&tip, hidden.as_deref(), scope)?;
    release.sections = sections(&commits, &config.changelog);
    Ok(Rendered {
        text: release.render(base.as_deref()),
        linked: base.is_some(),
    })
}

fn previous_tag<'a>(
    candidates: &'a [(&Tag, Version)],
    reachable: &HashSet<String>,
    before: Option<&Version>,
) -> Option<&'a Tag> {
    candidates
        .iter()
        .filter(|(tag, candidate)| {
            reachable.contains(&tag.commit) && before.is_none_or(|before| candidate < before)
        })
        .max_by_key(|(_, candidate)| candidate)
        .map(|(tag, _)| *tag)
}

const PACKAGE_PLACEHOLDER: &str = "{package}";
const VERSION_PLACEHOLDER: &str = "{version}";

/// Extracts the version capture from a tag name of one package.
fn tag_version(template: &str, package: &str, name: &str) -> Option<Version> {
    let template = template.replace(PACKAGE_PLACEHOLDER, package);
    let (prefix, suffix) = template.split_once(VERSION_PLACEHOLDER)?;
    Version::parse(name.strip_prefix(prefix)?.strip_suffix(suffix)?).ok()
}
