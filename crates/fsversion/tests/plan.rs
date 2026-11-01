mod common;

use std::error::Error;
use std::path::Path;

use fschangelog::Repository;
use fsconventions::{Bump, Config, LoadedConfig, ResolvedPackage};
use fsversion::plan;
use semver::Version;

fn loaded(root: &Path, text: &str) -> LoadedConfig {
    LoadedConfig {
        config: Config::from_toml(text).unwrap(),
        root: root.to_path_buf(),
        path: None,
    }
}

fn package<'a>(loaded: &'a LoadedConfig, packages: &'a mut Vec<ResolvedPackage>) -> &'a ResolvedPackage {
    packages.clear();
    packages.extend(loaded.packages().unwrap());
    &packages[0]
}

#[test]
fn uses_the_greatest_reachable_tag_version() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files("feat: start\n", 1, &[("src/lib.rs", "a\n")])?;
    fixture.tag("v0.1.0", 1)?;
    fixture.commit_files("feat: grow\n", 2, &[("src/lib.rs", "ab\n")])?;
    fixture.tag("v1.0.0", 2)?;
    fixture.commit_files("fix: correct\n", 3, &[("src/lib.rs", "abc\n")])?;

    let loaded = loaded(fixture.path(), "");
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let plan = plan(&repository, &loaded, package(&loaded, &mut packages), false)?;

    assert_eq!(plan.current, Some(Version::parse("1.0.0")?));
    assert_eq!(plan.bump, Bump::Patch);
    assert_eq!(plan.next, Some(Version::parse("1.0.1")?));
    assert_eq!(plan.tag.as_deref(), Some("v1.0.1"));
    assert_eq!(plan.commits, 1);
    assert_eq!(plan.line(), format!("{} 1.0.0 -> 1.0.1 (patch)", plan.package));
    assert!(plan.clean);
    Ok(())
}

#[test]
fn a_reachable_unparsable_tag_fails_naming_it() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("chore: start\n", 1)?;
    fixture.tag("v1.2.x", 1)?;

    let loaded = loaded(fixture.path(), "");
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let error = plan(&repository, &loaded, package(&loaded, &mut packages), false).unwrap_err();
    assert_eq!(error.code(), 1);
    assert!(error.to_string().contains("v1.2.x"));
    Ok(())
}

#[test]
fn equal_precedence_duplicates_fail_naming_both_tags() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("chore: start\n", 1)?;
    fixture.tag("v1.2.3+build.1", 1)?;
    fixture.tag("v1.2.3+build.2", 1)?;

    let loaded = loaded(fixture.path(), "");
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let error = plan(&repository, &loaded, package(&loaded, &mut packages), false).unwrap_err();
    assert_eq!(error.code(), 1);
    let message = error.to_string();
    assert!(message.contains("v1.2.3+build.1"));
    assert!(message.contains("v1.2.3+build.2"));
    Ok(())
}

#[test]
fn a_first_release_emits_the_configured_version() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("feat!: start fresh\n", 1)?;

    let loaded = loaded(fixture.path(), "[version]\nfirst-version = \"2.0.0\"\n");
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let plan = plan(&repository, &loaded, package(&loaded, &mut packages), false)?;

    assert_eq!(plan.current, None);
    assert_eq!(plan.next, Some(Version::parse("2.0.0")?));
    assert_eq!(plan.bump, Bump::Major);
    assert_eq!(plan.tag.as_deref(), Some("v2.0.0"));
    assert_eq!(plan.line(), format!("{} -> 2.0.0 (major)", plan.package));
    Ok(())
}

#[test]
fn no_releasable_commits_is_a_successful_noop() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("chore: start\n", 1)?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit("chore: tidy\n", 2)?;

    let loaded = loaded(fixture.path(), "");
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let plan = plan(&repository, &loaded, package(&loaded, &mut packages), false)?;

    assert_eq!(plan.next, None);
    assert_eq!(plan.bump, Bump::None);
    assert!(plan.steps.is_empty());
    assert_eq!(plan.commits, 0);
    assert_eq!(plan.line(), format!("{}: nothing to release", plan.package));
    Ok(())
}

#[test]
fn a_revert_cancels_its_target() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("chore: start\n", 1)?;
    fixture.tag("v1.0.0", 1)?;
    let feature = fixture.commit("feat: add a thing\n", 2)?;
    fixture.commit(
        &format!("revert: feat: add a thing\n\nThis reverts commit {feature}.\n"),
        3,
    )?;

    let loaded = loaded(fixture.path(), "");
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let plan = plan(&repository, &loaded, package(&loaded, &mut packages), false)?;

    assert_eq!(plan.next, None);
    assert_eq!(plan.bump, Bump::None);
    Ok(())
}

#[test]
fn configured_type_bumps_apply() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("chore: start\n", 1)?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit("security: harden parser\n", 2)?;

    let loaded = loaded(
        fixture.path(),
        "[commit]\ntypes = [\"chore\", \"security\"]\n\n[version.type-bumps]\nsecurity = \"minor\"\n",
    );
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let plan = plan(&repository, &loaded, package(&loaded, &mut packages), false)?;

    assert_eq!(plan.next, Some(Version::parse("1.1.0")?));
    assert_eq!(plan.bump, Bump::Minor);
    assert_eq!(plan.commits, 1);
    Ok(())
}

#[test]
fn package_commits_are_attributed_by_path() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "chore: scaffold\n",
        1,
        &[("crates/api/src/lib.rs", "a\n"), ("crates/web/src/lib.rs", "w\n")],
    )?;
    fixture.tag("api-v1.0.0", 1)?;
    fixture.tag("web-v1.0.0", 1)?;
    fixture.commit_files("fix(web): render\n", 2, &[("crates/web/src/lib.rs", "ww\n")])?;
    fixture.commit_files("feat(api): serve\n", 3, &[("crates/api/src/lib.rs", "aa\n")])?;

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
    );
    let mut packages = Vec::new();
    let repository = Repository::discover(fixture.path())?;
    let plan = plan(&repository, &loaded, package(&loaded, &mut packages), false)?;

    assert_eq!(plan.package, "api");
    assert_eq!(plan.current, Some(Version::parse("1.0.0")?));
    assert_eq!(plan.bump, Bump::Minor);
    assert_eq!(plan.next, Some(Version::parse("1.1.0")?));
    assert_eq!(plan.tag.as_deref(), Some("api-v1.1.0"));
    assert_eq!(plan.commits, 1);
    Ok(())
}
