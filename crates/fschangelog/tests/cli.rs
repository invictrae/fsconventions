mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(cwd: &Path, args: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_fschangelog"))
        .args(args)
        .current_dir(cwd)
        .output()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A repository with two declared packages, each owning one commit.
fn two_packages() -> Result<common::Fixture, Box<dyn std::error::Error>> {
    let mut fixture = common::Fixture::init(Some("https://github.com/invictrae/fscommit.git"))?;
    fs::create_dir_all(fixture.path().join("crates/api"))?;
    fs::create_dir_all(fixture.path().join("crates/web"))?;
    fs::write(
        fixture.path().join("conventions.toml"),
        r#"
[[version.packages]]
name = "api"
path = "crates/api"
changelog = "crates/api/CHANGELOG.md"

[[version.packages]]
name = "web"
path = "crates/web"
changelog = "crates/web/CHANGELOG.md"
"#,
    )?;
    fixture.commit_files(
        "feat: serve JSON\n",
        1_793_102_400,
        &[("crates/api/src/lib.rs", "pub fn serve() {}\n")],
    )?;
    fixture.commit_files(
        "feat: render pages\n",
        1_793_188_800,
        &[("crates/web/src/app.rs", "pub fn app() {}\n")],
    )?;
    Ok(fixture)
}

#[test]
fn each_package_writes_its_own_changelog() {
    let fixture = two_packages().unwrap();
    let api = fixture.path().join("crates/api/CHANGELOG.md");
    let web = fixture.path().join("crates/web/CHANGELOG.md");

    let output = run(
        fixture.path(),
        &["--package", "api", "-o", &api.display().to_string()],
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let api_text = fs::read_to_string(&api).unwrap();
    assert!(api_text.contains("serve JSON"), "{api_text}");
    assert!(!api_text.contains("render pages"), "{api_text}");

    let output = run(
        fixture.path(),
        &["--package", "web", "-o", &web.display().to_string()],
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let web_text = fs::read_to_string(&web).unwrap();
    assert!(web_text.contains("render pages"), "{web_text}");
    assert!(!web_text.contains("serve JSON"), "{web_text}");

    assert!(!fixture.path().join("CHANGELOG.md").exists());
}

#[test]
fn unknown_package_exits_2() {
    let fixture = two_packages().unwrap();

    let output = run(fixture.path(), &["--package", "nope"]).unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("nope"), "{output:?}");
}

#[test]
fn several_packages_need_a_package_flag() {
    let fixture = two_packages().unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("--package"), "{output:?}");
}

#[test]
fn a_missing_package_directory_exits_2() {
    let fixture = two_packages().unwrap();
    fs::remove_dir_all(fixture.path().join("crates/web")).unwrap();

    let output = run(fixture.path(), &["--package", "web"]).unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(stderr(&output).contains("crates/web"), "{output:?}");
}

#[test]
fn output_file_matches_stdout() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture
        .commit("feat: render a fragment\n", 1_793_102_400)
        .unwrap();
    let path = fixture.path().join("fragment.md");

    let output = run(fixture.path(), &["-o", &path.display().to_string()]).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("## [Unreleased]"), "{output:?}");
    assert_eq!(fs::read(&path).unwrap(), output.stdout);
    assert_eq!(stderr(&output), "");
}

#[test]
fn released_version_renders_a_first_release() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture
        .commit("feat: initial release\n", 1_793_102_400)
        .unwrap();
    fixture.tag("v1.0.0", 1_793_102_400).unwrap();

    let output = run(fixture.path(), &["--version", "1.0.0"]).unwrap();
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(text.starts_with("## [1.0.0] - 2026-10-27\n"), "{text}");
    assert!(text.contains("initial release"), "{text}");
}

#[test]
fn unknown_version_exits_1() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture
        .commit("feat: initial release\n", 1_793_102_400)
        .unwrap();
    fixture.tag("v1.0.0", 1_793_102_400).unwrap();

    let output = run(fixture.path(), &["--version", "9.9.9"]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("unknown version"), "{output:?}");
    assert_eq!(stdout(&output), "");
}

#[test]
fn missing_remote_prints_one_note_and_drops_links() {
    let mut fixture = common::Fixture::init(None).unwrap();
    fixture
        .commit("feat: render a fragment\n", 1_793_102_400)
        .unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(!stdout(&output).contains("https://"), "{output:?}");
    let errors = stderr(&output);
    let notes: Vec<&str> = errors.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(notes.len(), 1, "{output:?}");
    assert!(
        notes.first().is_some_and(|line| line.contains("origin")),
        "{output:?}"
    );
}

#[test]
fn empty_history_prints_nothing_and_leaves_the_file_untouched() {
    let mut fixture =
        common::Fixture::init(Some("https://github.com/invictrae/fscommit.git")).unwrap();
    fixture
        .commit("docs: explain scope rules\n", 1_793_102_400)
        .unwrap();
    let path = fixture.path().join("fragment.md");

    let output = run(fixture.path(), &["-o", &path.display().to_string()]).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
    assert!(!path.exists());
}
