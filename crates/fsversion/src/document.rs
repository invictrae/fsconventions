//! Addresses and rewrites version fields in TOML, JSON, and regex documents.

use std::collections::BTreeMap;
use std::ops::Range;

use fsconventions::{Key, KeySegment, TargetFormat};
use regex::Regex;
use semver::Version;
use serde_json::{Map, Value};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, TableLike};

/// A version target: a format plus the key or pattern that locates the version.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    format: TargetFormat,
    key: Option<&'a str>,
    regex: Option<&'a str>,
}

impl<'a> Target<'a> {
    /// Builds a target from the configured key or regex.
    #[must_use]
    pub const fn new(format: TargetFormat, key: Option<&'a str>, regex: Option<&'a str>) -> Self {
        Self { format, key, regex }
    }

    /// Reads the version the target addresses.
    pub fn read(&self, text: &str) -> Result<Version, Error> {
        match self.format {
            TargetFormat::Toml => {
                let document = parse_toml(text)?;
                let key = self.parsed_key()?;
                let item = resolve_toml(document.as_item(), &key)?;
                let value = item.as_str().ok_or_else(|| Error::NotString {
                    key: key.as_str().to_owned(),
                })?;
                parse_version(value)
            }
            TargetFormat::Json => {
                let document = parse_json(text)?;
                let key = self.parsed_key()?;
                let value = resolve_json(&document, &key)?;
                let value = value.as_str().ok_or_else(|| Error::NotString {
                    key: key.as_str().to_owned(),
                })?;
                parse_version(value)
            }
            TargetFormat::Regex => {
                let pattern = self.regex.unwrap_or_default();
                let compiled = compile_regex(pattern)?;
                parse_version(single_capture(&compiled, text, pattern)?)
            }
        }
    }

    /// Rewrites the version the target addresses.
    pub fn rewrite(&self, text: &str, next: &Version) -> Result<String, Error> {
        match self.format {
            TargetFormat::Toml => {
                let mut document = parse_toml(text)?;
                let key = self.parsed_key()?;
                let item = resolve_toml_mut(document.as_item_mut(), &key)?;
                let mut value = toml_edit::Value::from(next.to_string());
                if let Some(old) = item.as_value() {
                    *value.decor_mut() = old.decor().clone();
                }
                *item = Item::Value(value);
                Ok(document.to_string())
            }
            TargetFormat::Json => {
                let mut document = parse_json(text)?;
                let key = self.parsed_key()?;
                set_json(&mut document, &key, next)?;
                serialize_json(&document)
            }
            TargetFormat::Regex => {
                let pattern = self.regex.unwrap_or_default();
                let compiled = compile_regex(pattern)?;
                let range = capture_range(&compiled, text, pattern)?;
                let mut updated = text.to_owned();
                updated.replace_range(range, &next.to_string());
                Ok(updated)
            }
        }
    }

    fn parsed_key(&self) -> Result<Key, Error> {
        let text = self.key.ok_or(Error::NoKey)?;
        parse_key(text)
    }
}

fn parse_key(text: &str) -> Result<Key, Error> {
    Key::parse(text).ok_or_else(|| Error::InvalidKey(text.to_owned()))
}

fn parse_toml(text: &str) -> Result<DocumentMut, Error> {
    text.parse::<DocumentMut>()
        .map_err(|error| Error::Toml(error.to_string()))
}

fn parse_json(text: &str) -> Result<Value, Error> {
    serde_json::from_str(text).map_err(|error| Error::Json(error.to_string()))
}

fn serialize_json(value: &Value) -> Result<String, Error> {
    let mut updated =
        serde_json::to_string_pretty(value).map_err(|error| Error::Serialize(error.to_string()))?;
    updated.push('\n');
    Ok(updated)
}

fn parse_version(value: &str) -> Result<Version, Error> {
    Version::parse(value).map_err(|_| Error::InvalidVersion(value.to_owned()))
}

fn compile_regex(pattern: &str) -> Result<Regex, Error> {
    Regex::new(pattern).map_err(|error| Error::InvalidRegex(pattern.to_owned(), error.to_string()))
}

fn single_capture<'a>(regex: &Regex, text: &'a str, pattern: &str) -> Result<&'a str, Error> {
    let mut matches = regex.captures_iter(text);
    let Some(captures) = matches.next() else {
        return Err(Error::NoMatch(pattern.to_owned()));
    };
    if matches.next().is_some() {
        return Err(Error::SeveralMatches(pattern.to_owned()));
    }
    captures
        .get(1)
        .and_then(|capture| text.get(capture.range()))
        .ok_or_else(|| Error::NoCapture(pattern.to_owned()))
}

fn capture_range(regex: &Regex, text: &str, pattern: &str) -> Result<Range<usize>, Error> {
    let mut matches = regex.captures_iter(text);
    let Some(captures) = matches.next() else {
        return Err(Error::NoMatch(pattern.to_owned()));
    };
    if matches.next().is_some() {
        return Err(Error::SeveralMatches(pattern.to_owned()));
    }
    captures
        .get(1)
        .map(|capture| capture.range())
        .ok_or_else(|| Error::NoCapture(pattern.to_owned()))
}

fn resolve_toml<'a>(item: &'a Item, key: &Key) -> Result<&'a Item, Error> {
    let mut current = item;
    for segment in key.segments() {
        let table = current
            .as_table_like()
            .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
        current = match segment {
            KeySegment::Name(name) => table.get(name),
            KeySegment::Wildcard => {
                if table.len() > 1 {
                    return Err(Error::Ambiguous {
                        key: key.as_str().to_owned(),
                        count: table.len(),
                    });
                }
                table.iter().next().map(|(_, item)| item)
            }
        }
        .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
    }
    Ok(current)
}

fn resolve_toml_mut<'a>(item: &'a mut Item, key: &Key) -> Result<&'a mut Item, Error> {
    let mut current = item;
    for segment in key.segments() {
        let table = current
            .as_table_like_mut()
            .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
        current = match segment {
            KeySegment::Name(name) => table.get_mut(name),
            KeySegment::Wildcard => {
                if table.len() > 1 {
                    return Err(Error::Ambiguous {
                        key: key.as_str().to_owned(),
                        count: table.len(),
                    });
                }
                table.iter_mut().next().map(|(_, item)| item)
            }
        }
        .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
    }
    Ok(current)
}

fn resolve_json<'a>(value: &'a Value, key: &Key) -> Result<&'a Value, Error> {
    let mut current = value;
    for segment in key.segments() {
        let object = current
            .as_object()
            .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
        current = match segment {
            KeySegment::Name(name) => object.get(name),
            KeySegment::Wildcard => {
                if object.len() > 1 {
                    return Err(Error::Ambiguous {
                        key: key.as_str().to_owned(),
                        count: object.len(),
                    });
                }
                object.values().next()
            }
        }
        .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
    }
    Ok(current)
}

fn set_json(value: &mut Value, key: &Key, next: &Version) -> Result<(), Error> {
    let Some((last, parents)) = key.segments().split_last() else {
        return Err(Error::EmptyKey {
            key: key.as_str().to_owned(),
        });
    };
    let mut current = value;
    for segment in parents {
        let object = current
            .as_object_mut()
            .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
        current = match segment {
            KeySegment::Name(name) => object.get_mut(name),
            KeySegment::Wildcard => {
                if object.len() > 1 {
                    return Err(Error::Ambiguous {
                        key: key.as_str().to_owned(),
                        count: object.len(),
                    });
                }
                object.values_mut().next()
            }
        }
        .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
    }
    let KeySegment::Name(name) = last else {
        return Err(Error::WildcardField {
            key: key.as_str().to_owned(),
        });
    };
    let object = current
        .as_object_mut()
        .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
    object.insert(name.clone(), Value::String(next.to_string()));
    Ok(())
}

/// Rewrites the single lockfile entry a key and field match select.
pub fn rewrite_lockfile(
    text: &str,
    format: TargetFormat,
    key: &str,
    r#where: &BTreeMap<String, String>,
    absent: &[String],
    next: &Version,
) -> Result<String, Error> {
    let key = parse_key(key)?;
    match format {
        TargetFormat::Toml => {
            let mut document = parse_toml(text)?;
            set_lockfile_toml(&mut document, &key, r#where, absent, next)?;
            Ok(document.to_string())
        }
        TargetFormat::Json => {
            let mut document = parse_json(text)?;
            set_lockfile_json(&mut document, &key, r#where, absent, next)?;
            serialize_json(&document)
        }
        TargetFormat::Regex => Err(Error::LockfileFormat),
    }
}

/// Parses a TOML or JSON manifest into the value model used for lookups.
pub fn load(text: &str, format: TargetFormat) -> Result<Value, Error> {
    match format {
        TargetFormat::Toml => {
            let value: toml::Value = text
                .parse()
                .map_err(|error: toml::de::Error| Error::Toml(error.to_string()))?;
            serde_json::to_value(value).map_err(|error| Error::Convert(error.to_string()))
        }
        TargetFormat::Json => {
            serde_json::from_str(text).map_err(|error| Error::Json(error.to_string()))
        }
        TargetFormat::Regex => Err(Error::UnsupportedFormat),
    }
}

/// Resolves one dotted key against a parsed value.
pub fn lookup<'a>(value: &'a Value, key: &str) -> Result<&'a Value, Error> {
    let key = parse_key(key)?;
    let mut current = value;
    for segment in key.segments() {
        let object = current
            .as_object()
            .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
        current = match segment {
            KeySegment::Name(name) => object.get(name),
            KeySegment::Wildcard => {
                if object.len() > 1 {
                    return Err(Error::Ambiguous {
                        key: key.as_str().to_owned(),
                        count: object.len(),
                    });
                }
                object.values().next()
            }
        }
        .ok_or_else(|| Error::Missing(key.as_str().to_owned()))?;
    }
    Ok(current)
}

/// Expands a dotted table key into the matching objects and their paths.
pub fn expand<'a>(value: &'a Value, table: &str) -> Result<Tables<'a>, Error> {
    let key = parse_key(table)?;
    let mut tables = Vec::new();
    expand_into(value, key.segments(), "", &mut tables);
    Ok(tables)
}

/// The objects a table key expands to, each with its dotted path.
pub type Tables<'a> = Vec<(String, &'a Map<String, Value>)>;

fn expand_into<'a>(
    value: &'a Value,
    segments: &[KeySegment],
    prefix: &str,
    tables: &mut Tables<'a>,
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
    match first {
        KeySegment::Name(name) => {
            if let Some(child) = object.get(name) {
                expand_into(child, rest, &joined(prefix, name), tables);
            }
        }
        KeySegment::Wildcard => {
            for (name, child) in object {
                expand_into(child, rest, &joined(prefix, name), tables);
            }
        }
    }
}

fn joined(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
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

fn lockfile_field(key: &Key) -> Result<(String, &[KeySegment]), Error> {
    let Some((last, parents)) = key.segments().split_last() else {
        return Err(Error::EmptyKey {
            key: key.as_str().to_owned(),
        });
    };
    let KeySegment::Name(field) = last else {
        return Err(Error::WildcardField {
            key: key.as_str().to_owned(),
        });
    };
    Ok((field.clone(), parents))
}

fn set_lockfile_toml(
    document: &mut DocumentMut,
    key: &Key,
    r#where: &BTreeMap<String, String>,
    absent: &[String],
    next: &Version,
) -> Result<(), Error> {
    let (field, path) = lockfile_path_toml(document.as_item(), key, r#where, absent)?;
    let table = toml_object_mut(document.as_item_mut(), &path)
        .ok_or_else(|| Error::NoLockfileEntry(key.as_str().to_owned()))?;
    let mut value = toml_edit::Value::from(next.to_string());
    if let Some(old) = table.get(&field).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    table.insert(&field, Item::Value(value));
    Ok(())
}

fn lockfile_path_toml(
    item: &Item,
    key: &Key,
    r#where: &BTreeMap<String, String>,
    absent: &[String],
) -> Result<(String, Vec<TomlStep>), Error> {
    let (field, parents) = lockfile_field(key)?;
    let candidates: Vec<(Vec<TomlStep>, &dyn TableLike)> = toml_candidates(item, parents)
        .into_iter()
        .filter(|(_, candidate)| toml_matches(*candidate, r#where, absent))
        .collect();
    match candidates.len() {
        0 => Err(Error::NoLockfileEntry(key.as_str().to_owned())),
        1 => candidates
            .into_iter()
            .next()
            .map(|(path, _)| (field, path))
            .ok_or_else(|| Error::NoLockfileEntry(key.as_str().to_owned())),
        count => Err(Error::SeveralLockfileEntries {
            key: key.as_str().to_owned(),
            count,
        }),
    }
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

fn toml_matches(
    table: &dyn TableLike,
    r#where: &BTreeMap<String, String>,
    absent: &[String],
) -> bool {
    r#where
        .iter()
        .all(|(field, value)| table.get(field).and_then(Item::as_str) == Some(value.as_str()))
        && absent.iter().all(|field| table.get(field).is_none())
}

fn set_lockfile_json(
    document: &mut Value,
    key: &Key,
    r#where: &BTreeMap<String, String>,
    absent: &[String],
    next: &Version,
) -> Result<(), Error> {
    let (field, path) = lockfile_path_json(document, key, r#where, absent)?;
    let mut current = document;
    for name in &path {
        current = current
            .as_object_mut()
            .and_then(|object| object.get_mut(name))
            .ok_or_else(|| Error::NoLockfileEntry(key.as_str().to_owned()))?;
    }
    let object = current
        .as_object_mut()
        .ok_or_else(|| Error::NoLockfileEntry(key.as_str().to_owned()))?;
    object.insert(field, Value::String(next.to_string()));
    Ok(())
}

fn lockfile_path_json(
    value: &Value,
    key: &Key,
    r#where: &BTreeMap<String, String>,
    absent: &[String],
) -> Result<(String, Vec<String>), Error> {
    let (field, parents) = lockfile_field(key)?;
    let candidates: Vec<(Vec<String>, &Value)> = json_candidates(value, parents)
        .into_iter()
        .filter(|(_, candidate)| json_matches(candidate, r#where, absent))
        .collect();
    match candidates.len() {
        0 => Err(Error::NoLockfileEntry(key.as_str().to_owned())),
        1 => candidates
            .into_iter()
            .next()
            .map(|(path, _)| (field, path))
            .ok_or_else(|| Error::NoLockfileEntry(key.as_str().to_owned())),
        count => Err(Error::SeveralLockfileEntries {
            key: key.as_str().to_owned(),
            count,
        }),
    }
}

fn json_candidates<'a>(value: &'a Value, segments: &[KeySegment]) -> Vec<(Vec<String>, &'a Value)> {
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

fn json_matches(value: &Value, r#where: &BTreeMap<String, String>, absent: &[String]) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    r#where.iter().all(|(field, expected)| {
        object.get(field).and_then(Value::as_str) == Some(expected.as_str())
    }) && absent.iter().all(|field| !object.contains_key(field))
}

/// A document or target failure, before a caller adds its file label.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The configured key is not valid dotted syntax.
    #[error("`{0}` is not a valid key")]
    InvalidKey(String),
    /// A target has no key.
    #[error("has no key")]
    NoKey,
    /// A key has no segments.
    #[error("`{key}` is empty")]
    EmptyKey {
        /// The key as written.
        key: String,
    },
    /// A key ends with a wildcard where a field name is required.
    #[error("`{key}` ends with a wildcard")]
    WildcardField {
        /// The key as written.
        key: String,
    },
    /// A TOML document could not be parsed.
    #[error("not valid TOML: {0}")]
    Toml(String),
    /// A JSON document could not be parsed.
    #[error("not valid JSON: {0}")]
    Json(String),
    /// A TOML value could not be converted to the shared value model.
    #[error("cannot be converted to a JSON value: {0}")]
    Convert(String),
    /// A manifest does not have a supported extension.
    #[error("must end in `.toml` or `.json`")]
    UnsupportedFormat,
    /// A value could not be serialized.
    #[error("failed to serialize JSON: {0}")]
    Serialize(String),
    /// The addressed value is not a string.
    #[error("`{key}` does not hold a string")]
    NotString {
        /// The key as written.
        key: String,
    },
    /// The addressed value is not a semantic version.
    #[error("holds `{0}`, which is not a version")]
    InvalidVersion(String),
    /// A key matched no entry.
    #[error("has no key `{0}`")]
    Missing(String),
    /// A wildcard matched more than one entry.
    #[error("matches {count} entries for `{key}`; expected 1")]
    Ambiguous {
        /// The key as written.
        key: String,
        /// How many entries matched.
        count: usize,
    },
    /// A regex target's pattern is invalid.
    #[error("`{0}` is not a valid regular expression: {1}")]
    InvalidRegex(String, String),
    /// A regex target matched nothing.
    #[error("does not match `{0}`")]
    NoMatch(String),
    /// A regex target matched more than once.
    #[error("matches `{0}` more than once; exactly one match is required")]
    SeveralMatches(String),
    /// A regex target has no first capture.
    #[error("has no first capture in `{0}`")]
    NoCapture(String),
    /// A lockfile rule matched no entry.
    #[error("has no entry matching `{0}`")]
    NoLockfileEntry(String),
    /// A lockfile rule matched more than one entry.
    #[error("matches {count} entries for `{key}`; expected 1")]
    SeveralLockfileEntries {
        /// The key as written.
        key: String,
        /// How many entries matched.
        count: usize,
    },
    /// A lockfile rule asked for a regex format.
    #[error("lockfile format must be `toml` or `json`")]
    LockfileFormat,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn a_toml_target_reads_and_preserves_decorations() {
        let text = "# keep\n[package]\nname = \"demo\"\nversion = \"1.0.0\" # note\n";
        let target = Target::new(TargetFormat::Toml, Some("package.version"), None);

        assert_eq!(target.read(text).unwrap(), version("1.0.0"));
        let updated = target.rewrite(text, &version("1.1.0")).unwrap();
        assert!(updated.contains("version = \"1.1.0\" # note"), "{updated}");
        assert!(updated.contains("# keep"), "{updated}");
    }

    #[test]
    fn a_json_target_reads_and_rewrites_in_place() {
        let text = "{\n  \"name\": \"demo\",\n  \"version\": \"1.0.0\"\n}";
        let target = Target::new(TargetFormat::Json, Some("version"), None);

        assert_eq!(target.read(text).unwrap(), version("1.0.0"));
        let updated = target.rewrite(text, &version("1.1.0")).unwrap();
        assert!(updated.contains("\"version\": \"1.1.0\""), "{updated}");
        assert!(
            updated.starts_with("{\n  \"name\": \"demo\""),
            "key order changed: {updated}"
        );
    }

    #[test]
    fn a_regex_target_replaces_only_the_capture() {
        let text = "[package]\nversion = \"1.0.0\"\n";
        let target = Target::new(TargetFormat::Regex, None, Some(r#"version = "([^"]+)""#));

        assert_eq!(target.read(text).unwrap(), version("1.0.0"));
        let updated = target.rewrite(text, &version("1.1.0")).unwrap();
        assert_eq!(updated, "[package]\nversion = \"1.1.0\"\n");
    }

    #[test]
    fn quoted_key_segments_address_literal_dots() {
        let text =
            "[package]\nversion = \"1.0.0\"\n\n[dependencies.\"a.b\"]\nversion = \"2.0.0\"\n";
        let target = Target::new(
            TargetFormat::Toml,
            Some(r#"dependencies["a.b"].version"#),
            None,
        );

        assert_eq!(target.read(text).unwrap(), version("2.0.0"));
    }

    #[test]
    fn a_wildcard_with_several_entries_is_ambiguous() {
        let text = "[package]\na = \"1.0.0\"\nb = \"2.0.0\"\n";
        let target = Target::new(TargetFormat::Toml, Some("package.*"), None);

        let error = target.read(text).unwrap_err();
        assert!(matches!(error, Error::Ambiguous { count: 2, .. }));
    }

    #[test]
    fn a_lockfile_rule_updates_one_toml_entry() {
        let text = "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"other\"\nversion = \"2.0.0\"\n";
        let mut r#where = BTreeMap::new();
        r#where.insert("name".to_owned(), "demo".to_owned());

        let updated = rewrite_lockfile(
            text,
            TargetFormat::Toml,
            "package.*.version",
            &r#where,
            &[],
            &version("1.1.0"),
        )
        .unwrap();

        assert!(
            updated.contains("name = \"demo\"\nversion = \"1.1.0\""),
            "{updated}"
        );
        assert!(
            updated.contains("name = \"other\"\nversion = \"2.0.0\""),
            "{updated}"
        );
    }

    #[test]
    fn a_lockfile_rule_updates_one_json_entry() {
        let text = "{\n  \"packages\": {\n    \"node_modules/demo\": { \"version\": \"1.0.0\" },\n    \"node_modules/other\": { \"version\": \"2.0.0\" }\n  }\n}";
        let updated = rewrite_lockfile(
            text,
            TargetFormat::Json,
            r#"packages["node_modules/demo"].version"#,
            &BTreeMap::new(),
            &[],
            &version("1.1.0"),
        )
        .unwrap();

        assert!(
            updated.contains("\"node_modules/demo\": {\n      \"version\": \"1.1.0\""),
            "{updated}"
        );
        assert!(updated.contains("\"version\": \"2.0.0\""), "{updated}");
    }

    #[test]
    fn a_lockfile_rule_with_no_match_reports_it() {
        let text = "version = 4\n\n[[package]]\nname = \"other\"\nversion = \"2.0.0\"\n";
        let mut r#where = BTreeMap::new();
        r#where.insert("name".to_owned(), "demo".to_owned());

        let error = rewrite_lockfile(
            text,
            TargetFormat::Toml,
            "package.*.version",
            &r#where,
            &[],
            &version("1.1.0"),
        )
        .unwrap_err();

        assert!(matches!(error, Error::NoLockfileEntry(_)));
    }

    #[test]
    fn a_lockfile_rule_matching_several_entries_reports_it() {
        let text = "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"demo\"\nversion = \"0.9.0\"\n";
        let mut r#where = BTreeMap::new();
        r#where.insert("name".to_owned(), "demo".to_owned());

        let error = rewrite_lockfile(
            text,
            TargetFormat::Toml,
            "package.*.version",
            &r#where,
            &[],
            &version("1.1.0"),
        )
        .unwrap_err();

        assert!(matches!(
            error,
            Error::SeveralLockfileEntries { count: 2, .. }
        ));
    }

    #[test]
    fn lookup_and_expand_honor_quoted_segments() {
        let value = serde_json::json!({
            "package": { "a.b": "demo" },
            "dependencies": {
                "a.b": { "version": "1.0.0" }
            }
        });

        assert_eq!(
            lookup(&value, r#"package["a.b"]"#).unwrap(),
            &serde_json::json!("demo")
        );
        let tables = expand(&value, r#"dependencies["a.b"]"#).unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].0, "dependencies.a.b");
    }

    #[test]
    fn expand_walks_a_wildcard() {
        let value = serde_json::json!({
            "dependencies": {
                "a": { "version": "1.0.0" },
                "b": { "version": "2.0.0" }
            }
        });
        let tables = expand(&value, "dependencies.*").unwrap();
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0].0, "dependencies.a");
        assert_eq!(tables[1].0, "dependencies.b");
    }

    #[test]
    fn load_reads_toml_and_json() {
        let toml = load("[package]\nname = \"demo\"\n", TargetFormat::Toml).unwrap();
        assert_eq!(lookup(&toml, "package.name").unwrap(), "demo");

        let json = load("{\"name\":\"demo\"}", TargetFormat::Json).unwrap();
        assert_eq!(lookup(&json, "name").unwrap(), "demo");
    }
}
