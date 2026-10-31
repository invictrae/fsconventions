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
