mod common;

use std::error::Error;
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

fn warnings(output: &Output) -> Vec<String> {
    stderr(output)
        .lines()
        .filter(|line| line.starts_with("warning: "))
        .map(str::to_owned)
        .collect()
}

const CONFIG: &str = "\
[version]
tag-template = \"{package}-v{version}\"

[[version.packages]]
name = \"api\"
path = \"crates/api\"

[[version.packages]]
name = \"web\"
path = \"crates/web\"
";

#[test]
fn an_accepting_edge_prints_nothing() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = "\
[version]
tag-template = \"{package}-v{version}\"

[[version.packages]]
name = \"api\"
path = \"crates/api\"

[[version.packages]]
name = \"web\"
path = \"crates/web\"

[[version.packages]]
name = \"old\"
path = \"crates/old\"
";
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { path = \"../api\", version = \"^1.0.0\" }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
                (
                    "crates/old/Cargo.toml",
                    "[package]\nname = \"old\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = \"^0.1.0\"\n",
                ),
                ("crates/old/src/lib.rs", "pub fn o() {}\n"),
                (
                    "crates/undeclared/Cargo.toml",
                    "[package]\nname = \"undeclared\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = \"=1.0.0\"\n",
                ),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(warnings(&output).is_empty(), "{}", stderr(&output));

    let output = run(fixture.path(), &["--package", "api", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["dependents"], serde_json::json!([]));
}

#[test]
fn a_rejecting_edge_prints_one_line() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", CONFIG),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { path = \"../api\", version = \"=1.0.0\" }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        warnings(&output),
        ["warning: web crates/web/Cargo.toml: dependencies.demo-api =1.0.0 excludes 1.1.0"],
        "{}",
        stderr(&output)
    );

    let output = run(fixture.path(), &["--package", "api"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(warnings(&output).len(), 1, "{}", stderr(&output));
}

#[test]
fn json_mirrors_the_edges() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", CONFIG),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { path = \"../api\", version = \"=1.0.0\" }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(
        json["dependents"],
        serde_json::json!([{
            "package": "web",
            "manifest": "crates/web/Cargo.toml",
            "field": "dependencies.demo-api",
            "requirement": "=1.0.0"
        }])
    );
}

#[test]
fn a_target_table_edge_is_reported() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", CONFIG),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[target.'cfg(unix)'.dependencies]\napi-client = { package = \"demo-api\", path = \"../../api\", version = \"=1.0.0\" }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        warnings(&output),
        [
            "warning: web crates/web/Cargo.toml: target.cfg(unix).dependencies.api-client =1.0.0 excludes 1.1.0"
        ],
        "{}",
        stderr(&output)
    );
}

#[test]
fn npm_bare_versions_are_not_caret_ranges() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = "\
[version]
tag-template = \"{package}-v{version}\"

[[version.packages]]
name = \"api\"
path = \"crates/api\"

[[version.packages]]
name = \"web\"
path = \"crates/web\"

[[version.packages]]
name = \"site\"
path = \"crates/site\"
";
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/package.json",
                    "{\n  \"name\": \"web\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"demo-api\": \"1.0.0\"\n  }\n}\n",
                ),
                (
                    "crates/site/package.json",
                    "{\n  \"name\": \"site\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"demo-api\": \"1.0\"\n  }\n}\n",
                ),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(warnings(&output).len(), 2, "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["dependents"][0]["requirement"], "1.0.0");
    assert_eq!(json["dependents"][1]["requirement"], "1.0");
}

#[test]
fn a_first_release_reports_every_rejecting_edge() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = "\
[version]
tag-template = \"{package}-v{version}\"

[[version.packages]]
name = \"api\"
path = \"crates/api\"

[[version.packages]]
name = \"web\"
path = \"crates/web\"

[[version.packages]]
name = \"site\"
path = \"crates/site\"
";
    fixture
        .commit_files(
            "feat(api): start\n",
            1,
            &[
                ("conventions.toml", config),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { path = \"../api\", version = \"^1.0.0\" }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
                (
                    "crates/site/package.json",
                    "{\n  \"name\": \"site\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"demo-api\": \"^2.0.0\"\n  }\n}\n",
                ),
            ],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(warnings(&output).len(), 2, "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    let edges = json["dependents"].as_array().unwrap();
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[0]["package"], "web");
    assert_eq!(edges[0]["field"], "dependencies.demo-api");
    assert_eq!(edges[1]["package"], "site");
    assert_eq!(edges[1]["field"], "dependencies.demo-api");
}

#[test]
fn an_inherited_edge_names_the_workspace_root() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", CONFIG),
                (
                    "Cargo.toml",
                    "[workspace]\nmembers = [\"crates/api\", \"crates/web\"]\n\n[workspace.dependencies]\ndemo-api = \"=1.0.0\"\n",
                ),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { workspace = true }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
            ],
        ).unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        warnings(&output),
        [
            "warning: web crates/web/Cargo.toml: dependencies.demo-api =1.0.0 excludes 1.1.0 (via Cargo.toml)"
        ],
        "{}",
        stderr(&output)
    );
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["dependents"][0]["requirement_file"], "Cargo.toml");
}

#[test]
fn an_unreadable_dependent_is_skipped_with_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = "\
[version]
tag-template = \"{package}-v{version}\"

[[version.packages]]
name = \"api\"
path = \"crates/api\"

[[version.packages]]
name = \"broken\"
path = \"crates/broken\"
manifest = \"crates/broken/Cargo.toml\"
";
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                ("crates/broken/README.md", "no manifest here\n"),
            ],
        )
        .unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("note: skipped crates/broken/Cargo.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn the_report_does_not_change_the_exit_code() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", CONFIG),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"0.5.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { path = \"../api\", version = \"=1.0.0\" }\n",
                ),
                ("crates/web/src/lib.rs", "pub fn w() {}\n"),
            ],
        ).unwrap();
    fixture.tag("api-v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
        )
        .unwrap();

    let output = run(fixture.path(), &["--package", "api"]).unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(warnings(&output).len(), 1, "{}", stderr(&output));
}
