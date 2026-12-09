mod common;

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use fschangelog::{Repository, section};
use fsconventions::{Config, ResolvedPackage};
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

/// A repository holding two packages, each with its own commits.
fn two_packages() -> Result<(common::Fixture, Config), Box<dyn Error>> {
    let mut fixture = common::Fixture::init(Some("https://github.com/invictrae/fscommit.git"))?;
    fixture.commit_files(
        "feat(api): serve JSON\n",
        1_793_102_400,
        &[("crates/api/src/lib.rs", "pub fn serve() {}\n")],
    )?;
    fixture.commit_files(
        "feat(web): render pages\n",
        1_793_188_800,
        &[("crates/web/src/app.rs", "pub fn app() {}\n")],
    )?;
    fixture.commit_files(
        "fix(api): reject empty bodies\n",
        1_793_275_200,
        &[("crates/api/src/lib.rs", "pub fn serve(body: &str) {}\n")],
    )?;
    fixture.commit_files(
        "feat: document the repository\n",
        1_793_361_600,
        &[("README.md", "Two packages, two changelogs.\n")],
    )?;
    let config = Config::from_toml(
        r#"
[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages]]
name = "web"
path = "crates/web"
"#,
    )?;
    Ok((fixture, config))
}

fn package(fixture: &common::Fixture, name: &str) -> ResolvedPackage {
    let path = PathBuf::from(format!("crates/{name}"));
    ResolvedPackage {
        name: name.to_owned(),
        directory: fixture.path().join(&path),
        path,
        changelog: None,
        files: Vec::new(),
        lockfiles: Vec::new(),
        dependents: None,
    }
}

fn root_package(fixture: &common::Fixture) -> ResolvedPackage {
    ResolvedPackage {
        name: "root".to_owned(),
        path: PathBuf::new(),
        directory: fixture.path().to_path_buf(),
        changelog: None,
        files: Vec::new(),
        lockfiles: Vec::new(),
        dependents: None,
    }
}

fn expected(name: &str) -> Result<String, Box<dyn Error>> {
    let path = format!("{}/tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    Ok(fs::read_to_string(path)?.replace("\r\n", "\n"))
}

fn commit_ids(repository: &Repository) -> Result<Vec<String>, Box<dyn Error>> {
    let head = repository.head()?;
    Ok(repository
        .commits_between(&head, None, None)?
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
        &root_package(&fixture),
        &Config::default(),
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
        &root_package(&fixture),
        &Config::default(),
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
    let package = root_package(&fixture);
    let first = section(&repository, &package, &config, None).unwrap();
    let second = section(&repository, &package, &config, None).unwrap();
    assert_eq!(first, second);
}

#[test]
fn unknown_version_is_an_error() {
    let fixture = history(None).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let result = section(
        &repository,
        &root_package(&fixture),
        &Config::default(),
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
        &root_package(&fixture),
        &Config::default(),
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
        &root_package(&fixture),
        &Config::default(),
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

#[test]
fn each_package_renders_only_its_own_commits() {
    let (fixture, config) = two_packages().unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let api = section(&repository, &package(&fixture, "api"), &config, None).unwrap();
    let web = section(&repository, &package(&fixture, "web"), &config, None).unwrap();

    assert!(api.text.contains("serve JSON"), "{}", api.text);
    assert!(api.text.contains("reject empty bodies"), "{}", api.text);
    assert!(!api.text.contains("render pages"), "{}", api.text);
    assert!(web.text.contains("render pages"), "{}", web.text);
    assert!(!web.text.contains("serve JSON"), "{}", web.text);
    assert!(
        !api.text.contains("document the repository"),
        "{}",
        api.text
    );
    assert!(
        !web.text.contains("document the repository"),
        "{}",
        web.text
    );
}

#[test]
fn configured_sections_replace_the_default_order() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture.commit("feat: add a flag\n", 1_793_102_400).unwrap();
    fixture.commit("fix: drop a flag\n", 1_793_188_800).unwrap();
    fixture
        .commit("chore: tidy the manifest\n", 1_793_275_200)
        .unwrap();
    let config = Config::from_toml(
        r#"
[[changelog.sections]]
title = "Fixes"
types = ["fix"]

[[changelog.sections]]
title = "Features"
types = ["feat"]
"#,
    )
    .unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let rendered = section(&repository, &root_package(&fixture), &config, None).unwrap();

    let fixes = rendered.text.find("### Fixes").unwrap();
    let features = rendered.text.find("### Features").unwrap();
    assert!(fixes < features, "{}", rendered.text);
    assert!(!rendered.text.contains("### Added"), "{}", rendered.text);
    assert!(
        !rendered.text.contains("tidy the manifest"),
        "{}",
        rendered.text
    );
}

#[test]
fn the_tag_template_names_its_package() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture
        .commit_files(
            "feat: serve JSON\n",
            1_793_102_400,
            &[("crates/api/src/lib.rs", "pub fn serve() {}\n")],
        )
        .unwrap();
    fixture.tag("api-v0.1.0", 1_793_102_400).unwrap();
    fixture
        .commit_files(
            "feat: serve YAML\n",
            1_793_188_800,
            &[("crates/api/src/lib.rs", "pub fn serve() -> YAML {}\n")],
        )
        .unwrap();
    let config = Config::from_toml(
        r#"
[version]
tag-template = "{package}-v{version}"

[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages]]
name = "web"
path = "crates/web"
"#,
    )
    .unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let rendered = section(
        &repository,
        &package(&fixture, "api"),
        &config,
        Some(&Version::new(0, 1, 0)),
    )
    .unwrap();

    assert!(rendered.text.starts_with("## [0.1.0]"), "{}", rendered.text);
    assert!(rendered.text.contains("serve JSON"), "{}", rendered.text);
    assert!(!rendered.text.contains("serve YAML"), "{}", rendered.text);
}

#[test]
fn the_shared_default_sections_render_all_six_in_order() {
    let sections = fschangelog::changelog::sections(&[], &Config::default().changelog);
    let titles: Vec<&str> = sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    let shared: Vec<&str> = fsconventions::DEFAULT_SECTIONS
        .iter()
        .map(|(title, _)| *title)
        .collect();
    assert_eq!(titles, shared);
    assert_eq!(
        titles,
        [
            "Added",
            "Changed",
            "Deprecated",
            "Removed",
            "Fixed",
            "Security"
        ]
    );
}
