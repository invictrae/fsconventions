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
fn json_reports_every_plan_field() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files("chore: start\n", 1, &[("src/lib.rs", "a\n")])?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files("feat: grow\n", 2, &[("src/lib.rs", "ab\n")])?;

    let output = run(fixture.path(), &["--json"])?;
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output))?;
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
    Ok(())
}

#[test]
fn a_first_release_prints_the_configured_version() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files("feat: start\n", 1, &[("src/lib.rs", "a\n")])?;
    fs::write(
        fixture.path().join("conventions.toml"),
        "[version]\nfirst-version = \"2.0.0\"\n",
    )?;

    let output = run(fixture.path(), &[])?;
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).ends_with("-> 2.0.0 (minor)\n"));
    Ok(())
}

#[test]
fn dry_run_prefixes_the_plan_and_returns_the_real_code() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files("fix: start\n", 1, &[("src/lib.rs", "a\n")])?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files("fix: again\n", 2, &[("src/lib.rs", "ab\n")])?;

    let real = run(fixture.path(), &[])?;
    let dry = run(fixture.path(), &["--dry-run"])?;
    assert_eq!(real.status.code(), dry.status.code());
    assert!(stdout(&dry).starts_with("dry-run: "));
    assert_eq!(
        stdout(&dry).trim_start_matches("dry-run: "),
        stdout(&real)
    );
    Ok(())
}

#[test]
fn a_noop_prints_the_noop_line_and_exits_zero() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files("chore: start\n", 1, &[("src/lib.rs", "a\n")])?;
    fixture.tag("v1.0.0", 1)?;

    let output = run(fixture.path(), &["--json"])?;
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_str(&stdout(&output))?;
    assert!(json["next"].is_null());
    assert!(json["tag"].is_null());
    assert_eq!(json["bump"], "none");
    assert_eq!(json["steps"], serde_json::json!([]));
    Ok(())
}

#[test]
fn detached_head_exits_one() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("feat: start\n", 1)?;
    fixture.detach()?;

    let output = run(fixture.path(), &[])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("detached"));
    Ok(())
}

#[test]
fn an_in_progress_operation_exits_one() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit("feat: start\n", 1)?;
    fixture.state("MERGE_HEAD")?;

    let output = run(fixture.path(), &[])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("merge"));
    Ok(())
}

#[test]
fn a_bare_repository_exits_one() -> Result<(), Box<dyn Error>> {
    let fixture = common::Fixture::init_bare()?;
    let output = run(fixture.path(), &[])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("bare"));
    Ok(())
}

#[test]
fn an_unborn_head_exits_one() -> Result<(), Box<dyn Error>> {
    let fixture = common::Fixture::init()?;
    let output = run(fixture.path(), &[])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("HEAD has no commits"));
    Ok(())
}

#[test]
fn a_directory_without_a_repository_exits_one() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let output = run(directory.path(), &[])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(!stderr(&output).is_empty());
    Ok(())
}

#[test]
fn an_unknown_package_exits_two() -> Result<(), Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files("feat: start\n", 1, &[("api/src/lib.rs", "a\n")])?;
    fs::write(
        fixture.path().join("conventions.toml"),
        "[[version.packages]]\nname = \"api\"\npath = \"api\"\n",
    )?;

    let output = run(fixture.path(), &["--package", "nope"])?;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("nope"));
    Ok(())
}

#[test]
fn failures_emit_no_json() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let output = run(directory.path(), &["--json"])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).is_empty());
    Ok(())
}
