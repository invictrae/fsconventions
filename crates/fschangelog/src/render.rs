//! Selects the history range for one package and renders its section.

use std::collections::HashSet;

use fsconventions::{Config, ResolvedPackage, TagMatch, TagTemplate};
use semver::Version;

use crate::changelog::{Release, Rendered, sections};
use crate::history::{Error, Repository, Tag};

/// Renders the section for `package`: unreleased when `version` is `None`,
/// otherwise the release tagged with that version.
///
/// # Errors
///
/// Returns an error when the repository cannot be read, the requested version
/// is not tagged, or a reachable tag matches the template without a version.
pub fn section(
    repository: &Repository,
    package: &ResolvedPackage,
    config: &Config,
    version: Option<&Version>,
) -> Result<Rendered, Error> {
    let base = repository.origin_base();
    let template = TagTemplate::compile(&config.version.tag_template, &package.name)
        .map_err(|error| Error::Invalid(error.to_string()))?;
    let tags = repository.tags()?;
    let scope = (!package.path.as_os_str().is_empty()).then_some(package.path.as_path());

    let (mut release, tip, hidden) = if let Some(requested) = version {
        let mut matching = tags.iter().filter(|tag| {
            matches!(
                template.extract(&tag.name),
                TagMatch::Version(found) if found.cmp_precedence(requested).is_eq()
            )
        });
        let Some(tag) = matching.next() else {
            return Err(Error::UnknownVersion(format!(
                "unknown version `{requested}`, no reachable tag matches `{}`",
                config.version.tag_template
            )));
        };
        if let Some(other) = matching.next() {
            return Err(Error::Invalid(format!(
                "tags `{}` and `{}` both name version {requested}",
                tag.name, other.name
            )));
        }
        let reachable = repository.reachable_from(&tag.commit)?;
        let candidates = candidates(&template, &tags, &reachable)?;
        let previous = candidates
            .iter()
            .filter(|(_, candidate)| candidate.cmp_precedence(requested).is_lt())
            .max_by(|left, right| left.1.cmp_precedence(&right.1));
        let release = Release {
            version: Some(requested.to_string()),
            tag: Some(tag.name.clone()),
            previous_tag: previous.map(|pair| pair.0.name.clone()),
            date: Some(tag.date.clone()),
            sections: Vec::new(),
        };
        (
            release,
            tag.commit.clone(),
            previous.map(|pair| pair.0.commit.clone()),
        )
    } else {
        head_release(repository, &tags, &template, None)?
    };

    let commits = repository.commits_between(&tip, hidden.as_deref(), scope)?;
    release.sections = sections(&commits, &config.changelog);
    Ok(Rendered {
        text: release.render(base.as_deref()),
        linked: base.is_some(),
    })
}

/// Renders the section a release of `version` writes into the changelog.
///
/// The range is the unreleased range: from the greatest reachable tag to
/// `HEAD`. The heading carries `version`, the template's tag name, and `date`.
///
/// # Errors
///
/// Returns an error when the repository cannot be read or a reachable tag
/// matches the template without a version.
pub fn release_section(
    repository: &Repository,
    package: &ResolvedPackage,
    config: &Config,
    version: &Version,
    date: &str,
) -> Result<Rendered, Error> {
    let base = repository.origin_base();
    let template = TagTemplate::compile(&config.version.tag_template, &package.name)
        .map_err(|error| Error::Invalid(error.to_string()))?;
    let tags = repository.tags()?;
    let scope = (!package.path.as_os_str().is_empty()).then_some(package.path.as_path());
    let (mut release, tip, hidden) =
        head_release(repository, &tags, &template, Some((version, date)))?;
    let commits = repository.commits_between(&tip, hidden.as_deref(), scope)?;
    release.sections = sections(&commits, &config.changelog);
    Ok(Rendered {
        text: release.render(base.as_deref()),
        linked: base.is_some(),
    })
}

/// Builds the release at `HEAD`, optionally as a planned release with a version and date.
fn head_release(
    repository: &Repository,
    tags: &[Tag],
    template: &TagTemplate,
    planned: Option<(&Version, &str)>,
) -> Result<(Release, String, Option<String>), Error> {
    let tip = repository.head()?;
    let reachable = repository.reachable_from(&tip)?;
    let candidates = candidates(template, tags, &reachable)?;
    let previous = candidates.last().map(|(tag, _)| *tag);
    let release = Release {
        version: planned.map(|(version, _)| version.to_string()),
        tag: planned.map(|(version, _)| template.format(version)),
        previous_tag: previous.map(|tag| tag.name.clone()),
        date: planned.map(|(_, date)| date.to_owned()),
        sections: Vec::new(),
    };
    Ok((release, tip, previous.map(|tag| tag.commit.clone())))
}

/// Returns the reachable tags matching the template, in precedence order.
fn candidates<'a>(
    template: &TagTemplate,
    tags: &'a [Tag],
    reachable: &HashSet<String>,
) -> Result<Vec<(&'a Tag, Version)>, Error> {
    let names: Vec<&str> = tags
        .iter()
        .filter(|tag| reachable.contains(&tag.commit))
        .map(|tag| tag.name.as_str())
        .collect();
    let versions = template
        .versions(names)
        .map_err(|error| Error::Invalid(error.to_string()))?;
    Ok(versions
        .into_iter()
        .filter_map(|tagged| {
            tags.iter()
                .find(|tag| tag.name == tagged.tag)
                .map(|tag| (tag, tagged.version))
        })
        .collect())
}
