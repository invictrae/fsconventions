//! Classifies commits into a bump level and applies it to a version.

use std::collections::{HashMap, HashSet};

use semver::{BuildMetadata, Prerelease, Version};
use serde::Serialize;

use crate::config::{BreakingPre1, Config};
use crate::parse;

/// The size of a version bump, ordered from none to major.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bump {
    /// No release is needed.
    #[default]
    None,
    /// `x.y.z` to `x.y.(z+1)`.
    Patch,
    /// `x.y.z` to `x.(y+1).0`.
    Minor,
    /// `x.y.z` to `(x+1).0.0`.
    Major,
}

impl Bump {
    /// Returns the version after applying this bump to `base`.
    ///
    /// A prerelease base bumps its core and drops prerelease and build
    /// metadata; [`Bump::None`] returns the base without them.
    #[must_use]
    pub fn apply(self, base: &Version, breaking_pre_1: BreakingPre1) -> Version {
        if self == Self::None {
            return core(base.major, base.minor, base.patch);
        }
        if self == Self::Patch && !base.pre.is_empty() {
            return core(base.major, base.minor, base.patch);
        }
        match self {
            Self::Major if base.major >= 1 => core(base.major.saturating_add(1), 0, 0),
            Self::Major if base.minor >= 1 => match breaking_pre_1 {
                BreakingPre1::Major => core(1, 0, 0),
                BreakingPre1::Minor => core(0, base.minor.saturating_add(1), 0),
            },
            Self::Major => match breaking_pre_1 {
                BreakingPre1::Major => core(1, 0, 0),
                BreakingPre1::Minor => core(0, 1, 0),
            },
            Self::Minor if base.major >= 1 => core(base.major, base.minor.saturating_add(1), 0),
            Self::Minor if base.minor >= 1 => core(0, base.minor.saturating_add(1), 0),
            Self::Minor => core(0, 1, 0),
            Self::Patch => core(base.major, base.minor, base.patch.saturating_add(1)),
            Self::None => core(base.major, base.minor, base.patch),
        }
    }

    /// Returns the lowercase name used in output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Patch => "patch",
            Self::Minor => "minor",
            Self::Major => "major",
        }
    }
}

/// One commit handed to the analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommitInput<'a> {
    /// Full commit id.
    pub sha: &'a str,
    /// Raw commit message.
    pub message: &'a str,
    /// Committer time in seconds since the Unix epoch.
    pub time: i64,
    /// Number of parents.
    pub parents: usize,
}

/// Why a commit contributes no bump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    /// A merge commit.
    Merge,
    /// A `fixup!`, `squash!`, or `amend!` commit.
    Fixup,
    /// A message that is only a semantic version.
    SemverOnly,
    /// A message that does not match the commit grammar.
    Unconventional,
    /// A type outside `[commit].types`.
    UnknownType,
    /// A type whose configured level is `none`.
    NoBump,
}

impl IgnoreReason {
    /// Returns the reason in words.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Merge => "merge commit",
            Self::Fixup => "fixup or squash commit",
            Self::SemverOnly => "version-only message",
            Self::Unconventional => "not a conventional commit",
            Self::UnknownType => "type is not accepted",
            Self::NoBump => "type maps to no bump",
        }
    }
}

/// The outcome of one revert commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevertOutcome {
    /// The revert is active and cancels its target's effect.
    Toggled {
        /// The commit whose effect is cancelled.
        target: String,
    },
    /// Another active revert cancels this revert.
    Cancelled {
        /// The commit this revert would toggle.
        target: String,
    },
    /// The target is missing, ambiguous, later than the revert, or a broken chain.
    Unmatched {
        /// The target prefix as written, when there is one.
        target: Option<String>,
    },
}

/// What one commit did to the bump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    /// The commit contributes this level.
    Bump {
        /// The selected level.
        level: Bump,
        /// Where the level came from, such as `breaking` or `type-bumps.security`.
        source: String,
    },
    /// A normal commit whose effect an active revert removes.
    Reverted {
        /// The level it would have contributed.
        level: Bump,
        /// Where the level came from.
        source: String,
    },
    /// The commit is a revert.
    Revert(RevertOutcome),
    /// The commit is dropped from the calculation.
    Ignored(IgnoreReason),
}

/// One commit and what it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDisposition {
    /// Full commit id.
    pub sha: String,
    /// The effect on the bump.
    pub disposition: Disposition,
}

/// The bump selected from the commit range, with every disposition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// The greatest level any effective commit contributes.
    pub bump: Bump,
    /// How many effective commits contribute a bump.
    pub commits: usize,
    /// Every commit considered, in the order given.
    pub dispositions: Vec<CommitDisposition>,
}

/// Classifies `commits`, resolves reverts, and returns the selected bump.
#[must_use]
pub fn analyze<'a>(
    commits: impl IntoIterator<Item = CommitInput<'a>>,
    config: &Config,
) -> Analysis {
    let inputs: Vec<CommitInput<'a>> = commits.into_iter().collect();
    let mut records: HashMap<&str, Record> = HashMap::with_capacity(inputs.len());
    for input in &inputs {
        records.insert(input.sha, classify(input, config));
    }

    let mut reverts: HashMap<&str, Option<&str>> = HashMap::new();
    for input in &inputs {
        if let Some(Record::Revert { raw, .. }) = records.get(input.sha) {
            let resolved = raw
                .as_deref()
                .and_then(|prefix| resolve(prefix, &inputs, input.sha, input.time));
            reverts.insert(input.sha, resolved);
        }
    }

    let chain_ends = chain_ends(&reverts, &records);
    let active = active_reverts(&reverts, &chain_ends);
    let mut toggles: HashMap<&str, bool> = HashMap::new();
    for (revert, target) in &reverts {
        let Some(target) = target else {
            continue;
        };
        if !active.get(revert).copied().unwrap_or(false)
            || matches!(records.get(target), Some(Record::Revert { .. }))
        {
            continue;
        }
        let toggle = toggles.entry(target).or_insert(false);
        *toggle = !*toggle;
    }

    let mut bump = Bump::None;
    let mut count = 0_usize;
    let mut dispositions = Vec::with_capacity(inputs.len());
    for input in &inputs {
        let Some(record) = records.get(input.sha) else {
            continue;
        };
        let disposition = match record {
            Record::Ignored(reason) => Disposition::Ignored(*reason),
            Record::Normal { level, source } => {
                if toggles.get(input.sha).copied().unwrap_or(false) {
                    Disposition::Reverted {
                        level: *level,
                        source: source.clone(),
                    }
                } else {
                    if *level > bump {
                        bump = *level;
                    }
                    if *level != Bump::None {
                        count = count.saturating_add(1);
                    }
                    Disposition::Bump {
                        level: *level,
                        source: source.clone(),
                    }
                }
            }
            Record::Revert { raw, .. } => {
                let Some(target) = chain_ends.get(input.sha).copied().flatten() else {
                    dispositions.push(CommitDisposition {
                        sha: input.sha.to_owned(),
                        disposition: Disposition::Revert(RevertOutcome::Unmatched {
                            target: raw.clone(),
                        }),
                    });
                    continue;
                };
                let outcome = if active.get(input.sha).copied().unwrap_or(false) {
                    RevertOutcome::Toggled {
                        target: target.to_owned(),
                    }
                } else {
                    RevertOutcome::Cancelled {
                        target: target.to_owned(),
                    }
                };
                Disposition::Revert(outcome)
            }
        };
        dispositions.push(CommitDisposition {
            sha: input.sha.to_owned(),
            disposition,
        });
    }

    Analysis {
        bump,
        commits: count,
        dispositions,
    }
}

enum Record {
    Normal { level: Bump, source: String },
    Revert { raw: Option<String> },
    Ignored(IgnoreReason),
}

fn classify(input: &CommitInput<'_>, config: &Config) -> Record {
    if input.parents > 1 {
        return Record::Ignored(IgnoreReason::Merge);
    }
    let header = input.message.lines().next().unwrap_or_default();
    if ["fixup! ", "squash! ", "amend! "]
        .iter()
        .any(|prefix| header.starts_with(prefix))
    {
        return Record::Ignored(IgnoreReason::Fixup);
    }
    if Version::parse(header.trim()).is_ok() {
        return Record::Ignored(IgnoreReason::SemverOnly);
    }
    let Ok(parsed) = parse(input.message) else {
        return Record::Ignored(IgnoreReason::Unconventional);
    };
    if let Some(raw) = revert_target(input.message, parsed.kind) {
        return Record::Revert { raw: Some(raw) };
    }
    if parsed.kind == "revert" {
        return Record::Revert { raw: None };
    }
    if !config
        .commit
        .types
        .iter()
        .any(|accepted| accepted == parsed.kind)
    {
        return Record::Ignored(IgnoreReason::UnknownType);
    }
    let (level, source) = if parsed.breaking {
        (Bump::Major, "breaking".to_owned())
    } else if let Some(level) = config.version.type_bumps.get(parsed.kind) {
        let level = match level {
            crate::TypeBump::Minor => Bump::Minor,
            crate::TypeBump::Patch => Bump::Patch,
            crate::TypeBump::None => Bump::None,
        };
        (level, format!("type-bumps.{}", parsed.kind))
    } else {
        match parsed.kind {
            "feat" => (Bump::Minor, "default.feat".to_owned()),
            "fix" => (Bump::Patch, "default.fix".to_owned()),
            _ => (Bump::None, "default.none".to_owned()),
        }
    };
    if level == Bump::None && !parsed.breaking {
        return Record::Ignored(IgnoreReason::NoBump);
    }
    Record::Normal { level, source }
}

/// Returns the raw revert target, from a body marker or a `Refs:` footer.
fn revert_target(message: &str, kind: &str) -> Option<String> {
    for line in message.lines().skip(1) {
        let Some(rest) = line.trim().strip_prefix("This reverts commit ") else {
            continue;
        };
        let candidate = rest.trim_end_matches('.').trim();
        if is_hash_prefix(candidate) {
            return Some(candidate.to_owned());
        }
    }
    if kind != "revert" {
        return None;
    }
    for line in message.lines().skip(1) {
        let Some(rest) = line.trim().strip_prefix("Refs:") else {
            continue;
        };
        let candidate = rest.trim();
        if is_hash_prefix(candidate) {
            return Some(candidate.to_owned());
        }
    }
    None
}

fn is_hash_prefix(value: &str) -> bool {
    (7..=40).contains(&value.len()) && value.chars().all(|character| character.is_ascii_hexdigit())
}

fn resolve<'a>(
    prefix: &str,
    commits: &[CommitInput<'a>],
    revert: &str,
    revert_time: i64,
) -> Option<&'a str> {
    let mut found = None;
    for commit in commits {
        if commit.sha == revert || commit.time > revert_time || !commit.sha.starts_with(prefix) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(commit.sha);
    }
    found
}

/// Maps each revert to the normal commit its target chain ends at.
fn chain_ends<'a>(
    reverts: &HashMap<&'a str, Option<&'a str>>,
    records: &HashMap<&'a str, Record>,
) -> HashMap<&'a str, Option<&'a str>> {
    let mut ends = HashMap::with_capacity(reverts.len());
    for &revert in reverts.keys() {
        let mut current = reverts.get(revert).copied().flatten();
        let mut seen = HashSet::new();
        let end = loop {
            let Some(target) = current else {
                break None;
            };
            if !seen.insert(target) {
                break None;
            }
            match records.get(target) {
                Some(Record::Revert { .. }) => current = reverts.get(target).copied().flatten(),
                Some(_) => break Some(target),
                None => break None,
            }
        };
        ends.insert(revert, end);
    }
    ends
}

/// Returns whether each revert is itself uncancelled.
fn active_reverts<'a>(
    reverts: &HashMap<&'a str, Option<&'a str>>,
    chain_ends: &HashMap<&'a str, Option<&'a str>>,
) -> HashMap<&'a str, bool> {
    let mut targeting: HashMap<&'a str, Vec<&'a str>> = HashMap::new();
    for (&revert, target) in reverts {
        if let Some(target) = target
            && reverts.contains_key(target)
        {
            targeting.entry(target).or_default().push(revert);
        }
    }
    let mut active = HashMap::with_capacity(reverts.len());
    for &revert in reverts.keys() {
        let mut visiting = HashSet::new();
        let value = is_active(revert, &targeting, chain_ends, &mut active, &mut visiting);
        active.insert(revert, value);
    }
    active
}

fn is_active<'a>(
    revert: &'a str,
    targeting: &HashMap<&'a str, Vec<&'a str>>,
    chain_ends: &HashMap<&'a str, Option<&'a str>>,
    active: &mut HashMap<&'a str, bool>,
    visiting: &mut HashSet<&'a str>,
) -> bool {
    if let Some(value) = active.get(revert) {
        return *value;
    }
    if !visiting.insert(revert) {
        return false;
    }
    if chain_ends.get(revert).copied().flatten().is_none() {
        visiting.remove(revert);
        active.insert(revert, false);
        return false;
    }
    let mut count = 0_usize;
    for candidate in targeting.get(revert).into_iter().flatten() {
        if is_active(candidate, targeting, chain_ends, active, visiting) {
            count = count.saturating_add(1);
        }
    }
    visiting.remove(revert);
    let value = count.is_multiple_of(2);
    active.insert(revert, value);
    value
}

const fn core(major: u64, minor: u64, patch: u64) -> Version {
    Version {
        major,
        minor,
        patch,
        pre: Prerelease::EMPTY,
        build: BuildMetadata::EMPTY,
    }
}

/// Reports the arithmetic from `base` to the version `bump` produces.
#[must_use]
pub fn explain(base: &Version, bump: Bump, next: &Version) -> String {
    format!("{} {} -> {next}", base, bump.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> Config {
        Config::from_toml(text).unwrap()
    }

    #[test]
    fn every_row_of_the_bump_table() {
        let minor = config("");
        let major = config("[version]\nbreaking-pre-1 = \"major\"\n");
        let cases = [
            ("1.2.3", Bump::Major, &minor, "2.0.0"),
            ("1.2.3", Bump::Minor, &minor, "1.3.0"),
            ("1.2.3", Bump::Patch, &minor, "1.2.4"),
            ("0.2.3", Bump::Major, &minor, "0.3.0"),
            ("0.2.3", Bump::Major, &major, "1.0.0"),
            ("0.2.3", Bump::Minor, &minor, "0.3.0"),
            ("0.2.3", Bump::Patch, &minor, "0.2.4"),
            ("0.0.3", Bump::Major, &minor, "0.1.0"),
            ("0.0.3", Bump::Major, &major, "1.0.0"),
            ("0.0.3", Bump::Minor, &minor, "0.1.0"),
            ("0.0.3", Bump::Patch, &minor, "0.0.4"),
            ("1.2.3-rc.1", Bump::Major, &minor, "2.0.0"),
            ("1.2.3-rc.1", Bump::Minor, &minor, "1.3.0"),
            ("1.2.3-rc.1", Bump::Patch, &minor, "1.2.3"),
            ("0.2.3-rc.1", Bump::Major, &minor, "0.3.0"),
            ("0.2.3-rc.1", Bump::Minor, &minor, "0.3.0"),
            ("0.2.3-rc.1", Bump::Patch, &minor, "0.2.3"),
            ("0.0.3-rc.1", Bump::Major, &minor, "0.1.0"),
            ("0.0.3-rc.1", Bump::Minor, &minor, "0.1.0"),
            ("0.0.3-rc.1", Bump::Patch, &minor, "0.0.3"),
            ("1.2.3+build.5", Bump::Patch, &minor, "1.2.4"),
        ];
        for (base, bump, config, expected) in cases {
            let next = bump.apply(
                &Version::parse(base).unwrap(),
                config.version.breaking_pre_1,
            );
            assert_eq!(next.to_string(), expected, "{base} {bump:?}");
            assert!(next.pre.is_empty() && next.build.is_empty());
        }
    }

    #[test]
    fn breaking_beats_a_configured_level() {
        let config = config("[version.type-bumps]\nfeat = \"none\"\n");
        let analysis = analyze(
            [CommitInput {
                sha: "aaaaaaa",
                message: "feat!: drop support\n",
                time: 1,
                parents: 1,
            }],
            &config,
        );
        assert_eq!(analysis.bump, Bump::Major);
        assert_eq!(analysis.commits, 1);
    }

    #[test]
    fn configured_levels_apply() {
        let config = config(
            "[commit]\ntypes = [\"security\", \"chore\"]\n\n[version.type-bumps]\nsecurity = \"patch\"\nchore = \"none\"\n",
        );
        let analysis = analyze(
            [
                CommitInput {
                    sha: "aaaaaaa",
                    message: "security: harden parsing\n",
                    time: 1,
                    parents: 1,
                },
                CommitInput {
                    sha: "bbbbbbb",
                    message: "chore: tidy\n",
                    time: 2,
                    parents: 1,
                },
            ],
            &config,
        );
        assert_eq!(analysis.bump, Bump::Patch);
        assert_eq!(analysis.commits, 1);
        assert!(matches!(
            analysis.dispositions[1].disposition,
            Disposition::Ignored(IgnoreReason::NoBump)
        ));
    }

    #[test]
    fn a_revert_cancels_its_target() {
        let config = config("");
        let analysis = analyze(
            [
                CommitInput {
                    sha: "aaaaaaa1111",
                    message: "feat: add a thing\n",
                    time: 1,
                    parents: 1,
                },
                CommitInput {
                    sha: "bbbbbbb2222",
                    message: "revert: feat: add a thing\n\nThis reverts commit aaaaaaa1111.\n",
                    time: 2,
                    parents: 1,
                },
            ],
            &config,
        );
        assert_eq!(analysis.bump, Bump::None);
        assert_eq!(analysis.commits, 0);
        assert!(matches!(
            analysis.dispositions[0].disposition,
            Disposition::Reverted { .. }
        ));
        assert!(matches!(
            analysis.dispositions[1].disposition,
            Disposition::Revert(RevertOutcome::Toggled { .. })
        ));
    }

    #[test]
    fn two_reverts_cancel_each_other() {
        let config = config("");
        let analysis = analyze(
            [
                CommitInput {
                    sha: "aaaaaaa1111",
                    message: "feat: add a thing\n",
                    time: 1,
                    parents: 1,
                },
                CommitInput {
                    sha: "bbbbbbb2222",
                    message: "revert: feat: add a thing\n\nThis reverts commit aaaaaaa1111.\n",
                    time: 2,
                    parents: 1,
                },
                CommitInput {
                    sha: "ccccccc3333",
                    message: "revert: revert: feat: add a thing\n\nThis reverts commit bbbbbbb2222.\n",
                    time: 3,
                    parents: 1,
                },
            ],
            &config,
        );
        assert_eq!(analysis.bump, Bump::Minor);
        assert_eq!(analysis.commits, 1);
        assert!(matches!(
            analysis.dispositions[1].disposition,
            Disposition::Revert(RevertOutcome::Cancelled { .. })
        ));
    }

    #[test]
    fn two_reverts_of_one_target_cancel() {
        let config = config("");
        let analysis = analyze(
            [
                CommitInput {
                    sha: "aaaaaaa1111",
                    message: "feat: add a thing\n",
                    time: 1,
                    parents: 1,
                },
                CommitInput {
                    sha: "bbbbbbb2222",
                    message: "revert: feat: add a thing\n\nThis reverts commit aaaaaaa1111.\n",
                    time: 2,
                    parents: 1,
                },
                CommitInput {
                    sha: "ccccccc3333",
                    message: "revert: feat: add a thing\n\nThis reverts commit aaaaaaa1111.\n",
                    time: 3,
                    parents: 1,
                },
            ],
            &config,
        );
        assert_eq!(analysis.bump, Bump::Minor);
        assert_eq!(analysis.commits, 1);
        assert!(matches!(
            analysis.dispositions[0].disposition,
            Disposition::Bump { .. }
        ));
    }

    #[test]
    fn unmatched_reverts_contribute_nothing_and_are_reported() {
        let config = config("");
        let analysis = analyze(
            [
                CommitInput {
                    sha: "aaaaaaa1111",
                    message: "feat: add a thing\n",
                    time: 1,
                    parents: 1,
                },
                CommitInput {
                    sha: "bbbbbbb2222",
                    message: "revert: feat: add a thing\n\nThis reverts commit ffffffffffff.\n",
                    time: 2,
                    parents: 1,
                },
                CommitInput {
                    sha: "ccccccc3333",
                    message: "revert: unclear\n",
                    time: 3,
                    parents: 1,
                },
            ],
            &config,
        );
        assert_eq!(analysis.bump, Bump::Minor);
        assert_eq!(analysis.commits, 1);
        assert!(matches!(
            analysis.dispositions[1].disposition,
            Disposition::Revert(RevertOutcome::Unmatched { .. })
        ));
        assert!(matches!(
            analysis.dispositions[2].disposition,
            Disposition::Revert(RevertOutcome::Unmatched { target: None })
        ));
    }

    #[test]
    fn ignored_shapes_never_bump() {
        let config = config("");
        let analysis = analyze(
            [
                CommitInput {
                    sha: "aaaaaaa",
                    message: "Merge branch 'main'\n",
                    time: 1,
                    parents: 2,
                },
                CommitInput {
                    sha: "bbbbbbb",
                    message: "fixup! feat: add a thing\n",
                    time: 2,
                    parents: 1,
                },
                CommitInput {
                    sha: "ccccccc",
                    message: "1.2.3\n",
                    time: 3,
                    parents: 1,
                },
                CommitInput {
                    sha: "ddddddd",
                    message: "not conventional\n",
                    time: 4,
                    parents: 1,
                },
                CommitInput {
                    sha: "eeeeeee",
                    message: "wip: something\n",
                    time: 5,
                    parents: 1,
                },
            ],
            &config,
        );
        assert_eq!(analysis.bump, Bump::None);
        assert_eq!(analysis.commits, 0);
    }
}
