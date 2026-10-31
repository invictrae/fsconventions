//! Builds one changelog section and renders it as Markdown.

use std::cmp::Ordering;
use std::collections::HashSet;

use fsconventions::ChangelogConfig;

use crate::history::Commit;

/// The default Keep a Changelog sections and the commit types each collects.
const DEFAULT_SECTIONS: [(&str, &[&str]); 6] = [
    ("Added", &["feat"]),
    ("Changed", &["perf", "refactor"]),
    ("Deprecated", &[]),
    ("Removed", &[]),
    ("Fixed", &["fix"]),
    ("Security", &[]),
];

/// One rendered bullet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Whether the commit carries a breaking marker.
    pub breaking: bool,
    /// The commit scope, or `None` when absent or empty.
    pub scope: Option<String>,
    /// The commit description.
    pub description: String,
    /// Full commit id.
    pub sha: String,
    /// Issue references found in the commit body.
    pub issues: Vec<String>,
}

/// One `###` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The `###` heading text.
    pub title: String,
    /// Bullets, already ordered for rendering.
    pub entries: Vec<Entry>,
}

/// One release heading and the sections below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The released version; `None` when rendering unreleased commits.
    pub version: Option<String>,
    /// The tag naming this release, when it exists.
    pub tag: Option<String>,
    /// The tag the compare link starts at.
    pub previous_tag: Option<String>,
    /// The release date in UTC.
    pub date: Option<String>,
    /// Sections in render order.
    pub sections: Vec<Section>,
}

/// A rendered section and whether its links could be formed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// Markdown for stdout; empty when nothing rendered.
    pub text: String,
    /// Whether a link base was available.
    pub linked: bool,
}

impl Release {
    /// Renders the section, or returns an empty string when no bullet renders.
    #[must_use]
    pub fn render(&self, base: Option<&str>) -> String {
        if self
            .sections
            .iter()
            .all(|section| section.entries.is_empty())
        {
            return String::new();
        }
        let mut text = self.heading(base);
        text.push('\n');
        for section in &self.sections {
            if section.entries.is_empty() {
                continue;
            }
            text.push_str("\n### ");
            text.push_str(&section.title);
            text.push_str("\n\n");
            for (index, entry) in section.entries.iter().enumerate() {
                if index > 0 {
                    text.push('\n');
                }
                text.push_str(&bullet(entry, base));
            }
            text.push('\n');
        }
        text
    }

    fn heading(&self, base: Option<&str>) -> String {
        let label = self.version.as_deref().unwrap_or("Unreleased");
        let url = base.and_then(|base| match (&self.tag, &self.previous_tag) {
            (Some(tag), Some(previous)) => Some(format!("{base}/compare/{previous}...{tag}")),
            (None, Some(previous)) => Some(format!("{base}/compare/{previous}...HEAD")),
            _ => None,
        });
        let mut heading = url.map_or_else(
            || format!("## [{label}]"),
            |url| format!("## [{label}]({url})"),
        );
        if let Some(date) = &self.date {
            heading.push_str(" - ");
            heading.push_str(date);
        }
        heading
    }
}

/// Groups the range's commits into the configured sections.
///
/// Merge commits, non-conventional messages, and reverts never render.
/// A reverted commit is hidden by the revert that names it.
#[must_use]
pub fn sections(commits: &[Commit], config: &ChangelogConfig) -> Vec<Section> {
    let hidden = hidden_by_reverts(commits);
    let mut entries: Vec<Parsed<'_>> = commits
        .iter()
        .filter(|commit| commit.parents <= 1 && !hidden.contains(commit.sha.as_str()))
        .filter_map(parse_commit)
        .collect();
    entries.sort_by(entry_order);

    mapping(config)
        .into_iter()
        .map(|(title, types)| Section {
            title,
            entries: entries
                .iter()
                .filter(|entry| types.iter().any(|kind| kind.as_str() == entry.kind))
                .map(|entry| {
                    let inline = issue_numbers(entry.description);
                    Entry {
                        breaking: entry.breaking,
                        scope: entry.scope.map(str::to_owned),
                        description: entry.description.to_owned(),
                        sha: entry.commit.sha.clone(),
                        issues: issue_numbers(body_of(&entry.commit.message))
                            .into_iter()
                            .filter(|number| !inline.contains(number))
                            .collect(),
                    }
                })
                .collect(),
        })
        .collect()
}

struct Parsed<'a> {
    commit: &'a Commit,
    kind: &'a str,
    scope: Option<&'a str>,
    description: &'a str,
    breaking: bool,
}

fn parse_commit(commit: &Commit) -> Option<Parsed<'_>> {
    let message = fsconventions::parse(&commit.message).ok()?;
    if message.kind == "revert" {
        return None;
    }
    Some(Parsed {
        commit,
        kind: message.kind,
        scope: message.scope.filter(|scope| !scope.is_empty()),
        description: message.description,
        breaking: message.breaking,
    })
}

/// Collects the commits hidden by reverts, toggling one per revert.
fn hidden_by_reverts(commits: &[Commit]) -> HashSet<&str> {
    // shortcut: reverting a revert does not restore the original commit, upgrade if such history matters
    let mut ordered: Vec<&Commit> = commits
        .iter()
        .filter(|commit| commit.parents <= 1)
        .collect();
    ordered.sort_by(|left, right| {
        left.time
            .cmp(&right.time)
            .then_with(|| left.sha.cmp(&right.sha))
    });
    let mut hidden = HashSet::new();
    for commit in ordered {
        let Some(target) = fsconventions::parse(&commit.message)
            .ok()
            .filter(|message| message.kind == "revert")
            .and_then(|_| revert_target(&commit.message))
        else {
            continue;
        };
        let Some(target) = commits
            .iter()
            .find(|candidate| candidate.sha.starts_with(target))
        else {
            continue;
        };
        if !hidden.remove(target.sha.as_str()) {
            hidden.insert(target.sha.as_str());
        }
    }
    hidden
}

fn revert_target(message: &str) -> Option<&str> {
    for line in message.lines() {
        let Some(rest) = line.trim().strip_prefix("This reverts commit ") else {
            continue;
        };
        let end = rest
            .find(|character: char| !character.is_ascii_hexdigit())
            .unwrap_or(rest.len());
        let target = rest.get(..end)?;
        if (7..=40).contains(&target.len()) {
            return Some(target);
        }
    }
    None
}

fn body_of(message: &str) -> &str {
    message.split_once('\n').map_or("", |(_, body)| body)
}

fn mapping(config: &ChangelogConfig) -> Vec<(String, Vec<String>)> {
    if config.sections.is_empty() {
        DEFAULT_SECTIONS
            .iter()
            .map(|(title, types)| {
                (
                    (*title).to_owned(),
                    types.iter().map(|kind| (*kind).to_owned()).collect(),
                )
            })
            .collect()
    } else {
        config
            .sections
            .iter()
            .map(|section| (section.title.clone(), section.types.clone()))
            .collect()
    }
}

fn entry_order(left: &Parsed<'_>, right: &Parsed<'_>) -> Ordering {
    right
        .breaking
        .cmp(&left.breaking)
        .then_with(|| right.commit.time.cmp(&left.commit.time))
        .then_with(|| left.commit.sha.cmp(&right.commit.sha))
}

fn bullet(entry: &Entry, base: Option<&str>) -> String {
    let mut text = String::from("- ");
    if entry.breaking {
        text.push_str("**BREAKING** ");
    }
    if let Some(scope) = &entry.scope {
        text.push_str("**");
        text.push_str(&escape(scope));
        text.push_str(":** ");
    }
    let description = escape(&entry.description);
    text.push_str(&link_issues(&description, base));

    let mut references = vec![commit_reference(&entry.sha, base)];
    for number in &entry.issues {
        references.push(issue_reference(number, base));
    }
    text.push_str(" (");
    text.push_str(&references.join(", "));
    text.push(')');
    text
}

fn commit_reference(sha: &str, base: Option<&str>) -> String {
    let short = sha.get(..7).unwrap_or(sha);
    base.map_or_else(
        || format!("`{short}`"),
        |base| format!("[`{short}`]({base}/commit/{sha})"),
    )
}

fn issue_reference(number: &str, base: Option<&str>) -> String {
    base.map_or_else(
        || format!("#{number}"),
        |base| format!("[#{number}]({base}/issues/{number})"),
    )
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn issue_numbers(text: &str) -> Vec<String> {
    issue_spans(text)
        .into_iter()
        .map(|(_, _, number)| number.to_owned())
        .collect()
}

/// Replaces every `#N` preceded by start or whitespace with an issue link.
fn link_issues(text: &str, base: Option<&str>) -> String {
    let Some(base) = base else {
        return text.to_owned();
    };
    let mut linked = String::with_capacity(text.len());
    let mut cursor = 0;
    for (start, end, number) in issue_spans(text) {
        linked.push_str(text.get(cursor..start).unwrap_or_default());
        linked.push_str(&issue_reference(number, Some(base)));
        cursor = end;
    }
    linked.push_str(text.get(cursor..).unwrap_or_default());
    linked
}

fn issue_spans(text: &str) -> Vec<(usize, usize, &str)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let preceded = index
            .checked_sub(1)
            .is_none_or(|previous| bytes.get(previous).is_some_and(u8::is_ascii_whitespace));
        if bytes.get(index) == Some(&b'#') && preceded {
            let mut end = index.saturating_add(1);
            while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                end = end.saturating_add(1);
            }
            if end > index.saturating_add(1)
                && let Some(number) = text.get(index.saturating_add(1)..end)
            {
                spans.push((index, end, number));
                index = end;
                continue;
            }
        }
        index = index.saturating_add(1);
    }
    spans
}
