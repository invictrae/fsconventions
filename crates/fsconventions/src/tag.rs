//! Compiles the repository's tag template and extracts captured versions.

use semver::Version;

use crate::Error;

const PACKAGE_PLACEHOLDER: &str = "{package}";
const VERSION_PLACEHOLDER: &str = "{version}";

/// A tag template bound to one package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagTemplate {
    prefix: String,
    suffix: String,
}

/// What a tag name yields when matched against a compiled template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagMatch {
    /// The tag does not have the template's shape.
    NoMatch,
    /// The tag matches and captures a bare semantic version.
    Version(Version),
    /// The tag matches but the capture is not a semantic version.
    Unparsable,
}

/// A tag that matched a template and the version it captures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedVersion {
    /// Tag name without `refs/tags/`.
    pub tag: String,
    /// The captured version.
    pub version: Version,
}

impl TagTemplate {
    /// Compiles `template` for `package`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when a placeholder is unknown or repeated,
    /// `{version}` is missing, `{package}` is repeated, or the result is not a
    /// valid tag name.
    pub fn compile(template: &str, package: &str) -> Result<Self, Error> {
        let (prefix, suffix) = split_template(template)?;
        let prefix = prefix.replace(PACKAGE_PLACEHOLDER, package);
        let suffix = suffix.replace(PACKAGE_PLACEHOLDER, package);
        let sample = format!("{prefix}1.2.3{suffix}");
        check_ref_name(&sample).map_err(template_error)?;
        Ok(Self { prefix, suffix })
    }

    /// Returns the tag name for `version`.
    #[must_use]
    pub fn format(&self, version: &Version) -> String {
        format!("{}{version}{}", self.prefix, self.suffix)
    }

    /// Matches `name` against the template.
    #[must_use]
    pub fn extract(&self, name: &str) -> TagMatch {
        let Some(capture) = name
            .strip_prefix(self.prefix.as_str())
            .and_then(|rest| rest.strip_suffix(self.suffix.as_str()))
        else {
            return TagMatch::NoMatch;
        };
        Version::parse(capture).map_or(TagMatch::Unparsable, TagMatch::Version)
    }

    /// Returns every matching tag among `names`, sorted by precedence.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidTag`] naming the tag when a matching capture is
    /// not a semantic version, or naming both tags when two reach the same
    /// precedence.
    pub fn versions<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Result<Vec<TaggedVersion>, Error> {
        let mut versions = Vec::new();
        for name in names {
            match self.extract(name) {
                TagMatch::NoMatch => {}
                TagMatch::Unparsable => {
                    return Err(Error::InvalidTag {
                        message: format!(
                            "tag `{name}` matches the template `{}` but does not capture a semantic version",
                            self.label()
                        ),
                    });
                }
                TagMatch::Version(version) => versions.push(TaggedVersion {
                    tag: name.to_owned(),
                    version,
                }),
            }
        }
        versions.sort_by(|left, right| {
            left.version
                .cmp_precedence(&right.version)
                .then_with(|| left.tag.cmp(&right.tag))
        });
        for pair in versions.windows(2) {
            let [left, right] = pair else {
                continue;
            };
            if left.version.cmp_precedence(&right.version).is_eq() {
                return Err(Error::InvalidTag {
                    message: format!(
                        "tags `{}` and `{}` both name version {}",
                        left.tag, right.tag, left.version
                    ),
                });
            }
        }
        Ok(versions)
    }

    fn label(&self) -> String {
        format!("{}{VERSION_PLACEHOLDER}{}", self.prefix, self.suffix)
    }
}

/// Validates a template without binding it to a package.
///
/// # Errors
///
/// Returns [`Error::Config`] under the same conditions as [`TagTemplate::compile`],
/// and when `package_required` is set but `{package}` is absent.
pub fn validate(template: &str, package_required: bool) -> Result<(), Error> {
    let (prefix, suffix) = split_template(template)?;
    if package_required && !template.contains(PACKAGE_PLACEHOLDER) {
        return Err(template_error(format!(
            "must contain `{PACKAGE_PLACEHOLDER}` when several packages are declared"
        )));
    }
    let sample = format!(
        "{}1.2.3{}",
        prefix.replace(PACKAGE_PLACEHOLDER, "package"),
        suffix.replace(PACKAGE_PLACEHOLDER, "package")
    );
    check_ref_name(&sample).map_err(template_error)
}

/// Splits a template around its only `{version}` placeholder.
///
/// Both halves still contain `{package}`, if present.
fn split_template(template: &str) -> Result<(String, String), Error> {
    let mut version_count = 0_u8;
    let mut package_count = 0_u8;
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let after = rest.get(open.saturating_add(1)..).unwrap_or_default();
        let Some(close) = after.find('}') else {
            return Err(template_error("unclosed placeholder".to_owned()));
        };
        let token = format!("{{{}}}", after.get(..close).unwrap_or_default());
        let consumed = open.saturating_add(close).saturating_add(2);
        if token == VERSION_PLACEHOLDER {
            version_count = version_count.saturating_add(1);
        } else if token == PACKAGE_PLACEHOLDER {
            package_count = package_count.saturating_add(1);
        } else {
            return Err(template_error(format!(
                "unknown placeholder `{token}`, only `{{package}}` and `{{version}}` are allowed"
            )));
        }
        rest = rest.get(consumed..).unwrap_or_default();
    }
    if rest.contains('}') {
        return Err(template_error("unclosed placeholder".to_owned()));
    }
    if version_count != 1 {
        return Err(template_error(format!(
            "must contain `{VERSION_PLACEHOLDER}` exactly once"
        )));
    }
    if package_count > 1 {
        return Err(template_error(format!(
            "must contain `{PACKAGE_PLACEHOLDER}` at most once"
        )));
    }
    let (prefix, suffix) = template.split_once(VERSION_PLACEHOLDER).ok_or_else(|| {
        template_error(format!("must contain `{VERSION_PLACEHOLDER}` exactly once"))
    })?;
    Ok((prefix.to_owned(), suffix.to_owned()))
}

/// Returns whether `name` is a valid tag name.
fn check_ref_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("must not be empty".to_owned());
    }
    if name == "@" {
        return Err("must not be `@`".to_owned());
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return Err(format!("`{name}` must not have an empty path component"));
    }
    if name.contains("..") {
        return Err(format!("`{name}` must not contain `..`"));
    }
    if name.contains("@{") {
        return Err(format!("`{name}` must not contain `@{{`"));
    }
    for character in name.chars() {
        if character.is_control() || character == ' ' {
            return Err(format!(
                "`{name}` must not contain whitespace or control characters"
            ));
        }
        if matches!(character, '~' | '^' | ':' | '?' | '*' | '[' | '\\') {
            return Err(format!("`{name}` must not contain `{character}`"));
        }
    }
    for component in name.split('/') {
        if component.starts_with('.') || component.ends_with('.') {
            return Err(format!(
                "`{name}` must not have a component starting or ending with `.`"
            ));
        }
        if std::path::Path::new(component)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lock"))
        {
            return Err(format!(
                "`{name}` must not have a component ending in `.lock`"
            ));
        }
    }
    Ok(())
}

fn template_error(mut message: String) -> Error {
    message.insert_str(0, "version.tag-template: ");
    Error::Config { message }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(template: &str, package: &str) -> Result<TagTemplate, Error> {
        TagTemplate::compile(template, package)
    }

    #[test]
    fn formats_a_version_with_the_package() {
        let template = compile("{package}-v{version}", "api").unwrap();
        assert_eq!(template.format(&Version::new(1, 2, 3)), "api-v1.2.3");
    }

    #[test]
    fn extracts_only_the_capture_as_bare_semver() {
        let template = compile("v{version}", "api").unwrap();
        assert_eq!(
            template.extract("v1.2.3"),
            TagMatch::Version(Version::new(1, 2, 3))
        );
        assert_eq!(template.extract("api-v1.2.3"), TagMatch::NoMatch);
        assert_eq!(template.extract("v1.2"), TagMatch::Unparsable);
    }

    #[test]
    fn selects_the_greatest_version_by_precedence() {
        let template = compile("v{version}", "api").unwrap();
        let versions = template
            .versions(["v1.2.3", "v1.10.0", "nightly", "v1.2.3-rc.1"])
            .unwrap();
        assert_eq!(versions.last().unwrap().tag, "v1.10.0");
    }

    #[test]
    fn rejects_unparsable_captures_naming_the_tag() {
        let template = compile("v{version}", "api").unwrap();
        let error = template.versions(["v1.2.x"]).unwrap_err();
        assert!(error.to_string().contains("`v1.2.x`"));
    }

    #[test]
    fn rejects_equal_precedence_duplicates_naming_both_tags() {
        let template = compile("v{version}", "api").unwrap();
        let error = template
            .versions(["v1.2.3+build.1", "v1.2.3+build.2"])
            .unwrap_err();
        assert!(error.to_string().contains("`v1.2.3+build.1`"));
        assert!(error.to_string().contains("`v1.2.3+build.2`"));
    }

    #[test]
    fn ignores_tags_with_another_shape() {
        let template = compile("api-v{version}", "api").unwrap();
        let versions = template.versions(["web-v9.9.9", "api-v0.1.0"]).unwrap();
        assert_eq!(versions.len(), 1);
    }

    #[test]
    fn rejects_invalid_templates() {
        for template in ["v", "{version}-{version}", "{package}-{tag}", "v{version"] {
            assert!(compile(template, "api").is_err(), "{template}");
        }
        assert!(validate("v{version}", false).is_ok());
        assert!(validate("v{version}", true).is_err());
    }
}
