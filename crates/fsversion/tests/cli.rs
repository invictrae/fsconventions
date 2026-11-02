mod common;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(directory: &Path, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    Ok(Command::new(env!("CARGO_BIN_EXE_fsversion"))
        .current_dir(directory)
        .args(args)
        .output()?)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn json_reports_every_plan_field() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("chore: start\n", 1, &[("src/lib.rs", "a\n")])
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files("feat: grow\n", 2, &[("src/lib.rs", "ab\n")])
        .unwrap();

    let output = run(fixture.path(), &["--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["current"], "1.0.0");
    assert_eq!(json["next"], "1.1.0");
    assert_eq!(json["bump"], "minor");
    assert_eq!(json["tag"], "v1.1.0");
    assert_eq!(json["commits"], 1);
    assert_eq!(json["dry_run"], false);
    assert_eq!(json["clean"], true);
    assert_eq!(json["steps"], serde_json::json!(["version"]));
    assert_eq!(json["dependents"], serde_json::json!([]));
    assert!(json["package"].is_string());
}

#[test]
fn a_first_release_prints_the_configured_version() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("feat: start\n", 1, &[("src/lib.rs", "a\n")])
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[version]\nfirst-version = \"2.0.0\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).ends_with("-> 2.0.0 (minor)\n"));
}

#[test]
fn dry_run_prefixes_the_plan_and_returns_the_real_code() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("fix: start\n", 1, &[("src/lib.rs", "a\n")])
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files("fix: again\n", 2, &[("src/lib.rs", "ab\n")])
        .unwrap();

    let real = run(fixture.path(), &[]).unwrap();
    let dry = run(fixture.path(), &["--dry-run"]).unwrap();
    assert_eq!(real.status.code(), dry.status.code());
    assert!(stdout(&dry).starts_with("dry-run: "));
    assert_eq!(stdout(&dry).trim_start_matches("dry-run: "), stdout(&real));
}

#[test]
fn a_noop_prints_the_noop_line_and_exits_zero() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("chore: start\n", 1, &[("src/lib.rs", "a\n")])
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();

    let output = run(fixture.path(), &["--json"]).unwrap();
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert!(json["next"].is_null());
    assert!(json["tag"].is_null());
    assert_eq!(json["bump"], "none");
    assert_eq!(json["steps"], serde_json::json!([]));
}

#[test]
fn detached_head_exits_one() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("feat: start\n", 1).unwrap();
    fixture.detach().unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("detached"));
}

#[test]
fn an_in_progress_operation_exits_one() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture.commit("feat: start\n", 1).unwrap();
    fixture.state("MERGE_HEAD").unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("merge"));
}

#[test]
fn a_bare_repository_exits_one() {
    let fixture = common::Fixture::init_bare().unwrap();
    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("bare"));
}

#[test]
fn an_unborn_head_exits_one() {
    let fixture = common::Fixture::init().unwrap();
    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("HEAD has no commits"));
}

#[test]
fn a_directory_without_a_repository_exits_one() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(directory.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_ne!(stderr(&output), "");
}

#[test]
fn an_unknown_package_exits_two() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("feat: start\n", 1, &[("api/src/lib.rs", "a\n")])
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[[version.packages]]\nname = \"api\"\npath = \"api\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--package", "nope"]).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("nope"));
}

#[test]
fn an_invalid_lockfile_rule_exits_two() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("feat: start\n", 1, &[("api/src/lib.rs", "a\n")])
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[[version.packages]]\nname = \"api\"\npath = \"api\"\n\n[[version.packages.lockfiles]]\npath = \"Cargo.lock\"\nformat = \"regex\"\nkey = \"version\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("version.packages[0].lockfiles[0].format"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_ignored_file_does_not_make_the_tree_dirty() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[(".gitignore", "target/\n"), ("src/lib.rs", "a\n")],
        )
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files("feat: grow\n", 2, &[("src/lib.rs", "ab\n")])
        .unwrap();
    fs::create_dir_all(fixture.path().join("target")).unwrap();
    fs::write(fixture.path().join("target/artifact"), "ignored\n").unwrap();

    let output = run(fixture.path(), &["--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["clean"], true);
}

#[test]
fn an_unmatched_revert_is_reported() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files("chore: start\n", 1, &[("src/lib.rs", "a\n")])
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files("feat: grow\n", 2, &[("src/lib.rs", "ab\n")])
        .unwrap();
    fixture
        .commit_files(
            "revert: feat: grow\n\nThis reverts commit deadbeefdeadbeef.\n",
            3,
            &[("src/lib.rs", "abc\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &[]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("1.1.0"));
    assert!(stderr(&output).contains("unmatched revert"));
}

#[test]
fn failures_emit_no_json() {
    let directory = tempfile::tempdir().unwrap();
    let output = run(directory.path(), &["--json"]).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
}

#[test]
fn changelog_adds_a_step_and_dry_run_reports_each_write() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                (
                    "conventions.toml",
                    "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n",
                ),
                (
                    "Cargo.toml",
                    "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
                ),
                ("src/lib.rs", "pub fn a() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat: grow\n",
            2,
            &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--changelog", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["dry_run"], true);
    assert_eq!(json["steps"], serde_json::json!(["version", "changelog"]));
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("would write Cargo.toml"),
        "{diagnostics}"
    );
    assert!(
        diagnostics.contains("would write CHANGELOG.md"),
        "{diagnostics}"
    );
    assert!(
        fs::read_to_string(fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
    assert!(!fixture.path().join("CHANGELOG.md").exists());
}

#[test]
fn an_apply_failure_emits_no_json() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[("api/src/lib.rs", "pub fn api() {}\n")],
        )
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("api/src/lib.rs", "pub fn api() {}\npub fn grow() {}\n")],
        )
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[[version.packages]]\nname = \"api\"\npath = \"api\"\n\n[[version.packages.files]]\npath = \"api/Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--json"]).unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("api/Cargo.toml"));
}

#[test]
fn json_lists_the_commit_and_tag_steps() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                (
                    "conventions.toml",
                    "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n",
                ),
                (
                    "Cargo.toml",
                    "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
                ),
                ("src/lib.rs", "pub fn a() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat: grow\n",
            2,
            &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();
    fixture
        .config("[user]\n\tname = Release Bot\n\temail = bot@example.com\n")
        .unwrap();

    let output = run(
        fixture.path(),
        &["--commit", "--tag", "--dry-run", "--json"],
    )
    .unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(
        json["steps"],
        serde_json::json!(["version", "commit", "tag"])
    );
}
