mod common;

use std::error::Error;
use std::path::Path;

use fschangelog::Repository;
use fsconventions::{Bump, Config, LoadedConfig, ResolvedPackage};
use fsversion::Request;
use fsversion::plan;
use semver::Version;

fn loaded(root: &Path, text: &str) -> Result<LoadedConfig, Box<dyn Error>> {
    Ok(LoadedConfig {
        config: Config::from_toml(text)?,
        root: root.to_path_buf(),
        path: None,
    })
}

fn packages(loaded: &LoadedConfig) -> Result<Vec<ResolvedPackage>, Box<dyn Error>> {
    Ok(loaded.packages()?)
}

#[test]
fn uses_the_greatest_reachable_tag_version() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("feat: start\n", 1, &[("src/lib.rs", "a\n")])
        .unwrap();
    fixture.tag("v0.1.0", 1).unwrap();
    fixture
        .commit_files("feat: grow\n", 2, &[("src/lib.rs", "ab\n")])
        .unwrap();
    fixture.tag("v1.0.0", 2).unwrap();
    fixture
        .commit_files("fix: correct\n", 3, &[("src/lib.rs", "abc\n")])
        .unwrap();

    let loaded = loaded(fixture.path(), "").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.current, Some(Version::parse("1.0.0").unwrap()));
    assert_eq!(plan.bump, Bump::Patch);
    assert_eq!(plan.next, Some(Version::parse("1.0.1").unwrap()));
    assert_eq!(plan.tag.as_deref(), Some("v1.0.1"));
    assert_eq!(plan.commits, 1);
    assert_eq!(
        plan.line(),
        format!("{} 1.0.0 -> 1.0.1 (patch)", plan.package)
    );
    assert!(plan.clean);
}

#[test]
fn a_reachable_unparsable_tag_fails_naming_it() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("chore: start\n", 1).unwrap();
    fixture.tag("v1.2.x", 1).unwrap();

    let loaded = loaded(fixture.path(), "").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let error = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap_err();
    assert_eq!(error.code(), 1);
    assert!(error.to_string().contains("v1.2.x"));
}

#[test]
fn equal_precedence_duplicates_fail_naming_both_tags() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("chore: start\n", 1).unwrap();
    fixture.tag("v1.2.3+build.1", 1).unwrap();
    fixture.tag("v1.2.3+build.2", 1).unwrap();

    let loaded = loaded(fixture.path(), "").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let error = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap_err();
    assert_eq!(error.code(), 1);
    let message = error.to_string();
    assert!(message.contains("v1.2.3+build.1"));
    assert!(message.contains("v1.2.3+build.2"));
}

#[test]
fn a_first_release_emits_the_configured_version() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("feat!: start fresh\n", 1).unwrap();

    let loaded = loaded(fixture.path(), "[version]\nfirst-version = \"2.0.0\"\n").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.current, None);
    assert_eq!(plan.next, Some(Version::parse("2.0.0").unwrap()));
    assert_eq!(plan.bump, Bump::Major);
    assert_eq!(plan.tag.as_deref(), Some("v2.0.0"));
    assert_eq!(plan.line(), format!("{} -> 2.0.0 (major)", plan.package));
}

#[test]
fn no_releasable_commits_is_a_successful_noop() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("chore: start\n", 1).unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture.commit("chore: tidy\n", 2).unwrap();

    let loaded = loaded(fixture.path(), "").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.next, None);
    assert_eq!(plan.bump, Bump::None);
    assert_eq!(plan.steps, Vec::new());
    assert_eq!(plan.commits, 0);
    assert_eq!(plan.line(), format!("{}: nothing to release", plan.package));
}

#[test]
fn a_tagless_repository_without_releasable_commits_is_a_noop() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("chore: start\n", 1).unwrap();

    let loaded = loaded(fixture.path(), "").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.current, None);
    assert_eq!(plan.next, None);
    assert_eq!(plan.bump, Bump::None);
    assert_eq!(plan.steps, Vec::new());
}

#[test]
fn a_revert_cancels_its_target() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("chore: start\n", 1).unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    let feature = fixture.commit("feat: add a thing\n", 2).unwrap();
    fixture
        .commit(
            &format!("revert: feat: add a thing\n\nThis reverts commit {feature}.\n"),
            3,
        )
        .unwrap();

    let loaded = loaded(fixture.path(), "").unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.next, None);
    assert_eq!(plan.bump, Bump::None);
}

#[test]
fn configured_type_bumps_apply() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("chore: start\n", 1).unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture.commit("security: harden parser\n", 2).unwrap();

    let loaded = loaded(
        fixture.path(),
        "[commit]\ntypes = [\"chore\", \"security\"]\n\n[version.type-bumps]\nsecurity = \"minor\"\n",
    )
    .unwrap();
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.next, Some(Version::parse("1.1.0").unwrap()));
    assert_eq!(plan.bump, Bump::Minor);
    assert_eq!(plan.commits, 1);
}

#[test]
fn package_commits_are_attributed_by_path() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: scaffold\n",
            1,
            &[
                ("crates/api/src/lib.rs", "a\n"),
                ("crates/web/src/lib.rs", "w\n"),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture.tag("web-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "fix(web): render\n",
            2,
            &[("crates/web/src/lib.rs", "ww\n")],
        )
        .unwrap();
    fixture
        .commit_files(
            "feat(api): serve\n",
            3,
            &[("crates/api/src/lib.rs", "aa\n")],
        )
        .unwrap();

    let loaded = loaded(
        fixture.path(),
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
    let packages = packages(&loaded).unwrap();
    let repository = Repository::discover(fixture.path()).unwrap();
    let plan = plan(
        &repository,
        &loaded,
        packages.first().unwrap(),
        Request::default(),
    )
    .unwrap();

    assert_eq!(plan.package, "api");
    assert_eq!(plan.current, Some(Version::parse("1.0.0").unwrap()));
    assert_eq!(plan.bump, Bump::Minor);
    assert_eq!(plan.next, Some(Version::parse("1.1.0").unwrap()));
    assert_eq!(plan.tag.as_deref(), Some("api-v1.1.0"));
    assert_eq!(plan.commits, 1);
}
