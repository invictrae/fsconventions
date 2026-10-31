mod common;

use std::error::Error;
use std::fs;

use fschangelog::{Repository, section};
use fsconventions::Config;
use semver::Version;

fn history(origin: Option<&str>) -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init(origin)?;
    fixture.commit("feat: bootstrap\n", 1_792_497_600)?;
    fixture.tag("v1.2.3", 1_792_497_600)?;
    let quoted = fixture.commit("feat(parser): support quoted keys\n", 1_792_584_000)?;
    fixture.commit("fix: reject duplicate keys\n\nCloses #12\n", 1_792_670_400)?;
    fixture.commit(
        "feat!: drop legacy v0 grammar\n\nBREAKING CHANGE: the v0 grammar is gone.\nRefs: #14\n",
        1_792_756_800,
    )?;
    fixture.commit("perf: stream tokens instead of buffering\n", 1_792_843_200)?;
    fixture.commit("refactor: split lexer from parser\n", 1_792_929_600)?;
    fixture.commit(
        &format!("revert: feat(parser): support quoted keys\n\nThis reverts commit {quoted}.\n"),
        1_793_016_000,
    )?;
    fixture.commit("chore(deps): bump serde\n", 1_793_016_000)?;
    fixture.commit("docs: explain scope rules\n", 1_793_102_400)?;
    fixture.commit(
        "feat(parser)!: require explicit numeric units\n",
        1_793_188_800,
    )?;
    fixture.commit(
        "fix(parser): handle CRLF line endings\n\nFixes #21\n",
        1_793_275_200,
    )?;
    fixture.commit("feat(ui): escape [brackets] and *stars*\n", 1_793_448_000)?;
    fixture.tag("v2.0.0", 1_793_448_000)?;
    fixture.commit("feat: preview the next section\n", 1_793_620_800)?;
    fixture.commit("perf: reuse buffers\n\nRefs: #41\n", 1_793_707_200)?;
    fixture.commit("fix: handle empty ranges, see #40\n", 1_793_793_600)?;
    Ok(fixture)
}

fn expected(name: &str) -> Result<String, Box<dyn Error>> {
    let path = format!("{}/tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    Ok(fs::read_to_string(path)?.replace("\r\n", "\n"))
}

fn commit_ids(repository: &Repository) -> Result<Vec<String>, Box<dyn Error>> {
    let head = repository.head()?;
    Ok(repository
        .commits_between(&head, None)?
        .into_iter()
        .map(|commit| commit.sha)
        .collect())
}

/// Replaces the fixture's commit ids with `<sha7>` and `<sha40>` placeholders.
fn normalize(text: &str, shas: &[String]) -> String {
    let mut normalized = text.to_owned();
    for sha in shas {
        normalized = normalized.replace(sha, "<sha40>");
    }
    for sha in shas {
        if let Some(short) = sha.get(..7) {
            normalized = normalized.replace(short, "<sha7>");
        }
    }
    normalized
}

#[test]
fn released_section_matches_golden() {
    let fixture = history(Some("git@github.com:invictrae/fscommit.git")).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let rendered = section(
        &repository,
        &Config::default().changelog,
        "v{version}",
        Some(&Version::new(2, 0, 0)),
    )
    .unwrap();
    assert!(rendered.linked);
    let actual = normalize(&rendered.text, &commit_ids(&repository).unwrap());
    assert_eq!(actual, expected("released.md").unwrap());
}

#[test]
fn unreleased_section_matches_golden() {
    let fixture = history(Some("git@github.com:invictrae/fscommit.git")).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let rendered = section(
        &repository,
        &Config::default().changelog,
        "v{version}",
        None,
    )
    .unwrap();
    let actual = normalize(&rendered.text, &commit_ids(&repository).unwrap());
    assert_eq!(actual, expected("unreleased.md").unwrap());
}

#[test]
fn identical_history_renders_identical_bytes() {
    let fixture = history(Some("git@github.com:invictrae/fscommit.git")).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let config = Config::default();
    let first = section(&repository, &config.changelog, "v{version}", None).unwrap();
    let second = section(&repository, &config.changelog, "v{version}", None).unwrap();
    assert_eq!(first, second);
}

#[test]
fn unknown_version_is_an_error() {
    let fixture = history(None).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let result = section(
        &repository,
        &Config::default().changelog,
        "v{version}",
        Some(&Version::new(9, 9, 9)),
    );
    assert!(result.is_err());
}

#[test]
fn empty_range_renders_nothing() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture
        .commit("docs: explain scope rules\n", 1_793_102_400)
        .unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let rendered = section(
        &repository,
        &Config::default().changelog,
        "v{version}",
        None,
    )
    .unwrap();
    assert_eq!(rendered.text, "");
    assert!(rendered.linked);
}

#[test]
fn missing_remote_drops_every_link() {
    let mut fixture = common::Fixture::init(None).unwrap();
    fixture
        .commit("fix: reject #7 duplicate keys\n", 1_792_670_400)
        .unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let rendered = section(
        &repository,
        &Config::default().changelog,
        "v{version}",
        None,
    )
    .unwrap();
    assert!(!rendered.linked);
    assert!(!rendered.text.contains("https://"), "{}", rendered.text);
    assert!(!rendered.text.contains("]("), "{}", rendered.text);
    assert!(
        rendered.text.contains("(`"),
        "commit reference missing: {}",
        rendered.text
    );
}
