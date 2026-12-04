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

fn notes(output: &Output) -> Vec<String> {
    stderr(output)
        .lines()
        .filter(|line| line.starts_with("note: skipped"))
        .map(str::to_owned)
        .collect()
}

fn cargo(name: &str, path: &str) -> String {
    format!(
        "[[version.packages]]\nname = \"{name}\"\npath = \"{path}\"\n\n[version.packages.dependents]\nmanifest = \"{path}/Cargo.toml\"\nname-key = \"package.name\"\ntables = [\"dependencies\", \"dev-dependencies\", \"build-dependencies\", \"target.*.dependencies\"]\nrequirement = \"cargo\"\nrename-key = \"package\"\n"
    )
}

fn cargo_workspace(name: &str, path: &str) -> String {
    format!(
        "{}workspace = {{ table = \"workspace.dependencies\", marker = \"workspace\" }}\n",
        cargo(name, path)
    )
}

fn npm(name: &str, path: &str) -> String {
    format!(
        "[[version.packages]]\nname = \"{name}\"\npath = \"{path}\"\n\n[version.packages.dependents]\nmanifest = \"{path}/package.json\"\nname-key = \"name\"\ntables = [\"dependencies\", \"devDependencies\", \"peerDependencies\", \"optionalDependencies\"]\nrequirement = \"npm\"\n"
    )
}

fn plain(name: &str, path: &str) -> String {
    format!("[[version.packages]]\nname = \"{name}\"\npath = \"{path}\"\n")
}

const HEADER: &str = "[version]\ntag-template = \"{package}-v{version}\"\n";

fn config(packages: &[String]) -> String {
    let mut config = HEADER.to_owned();
    for package in packages {
        config.push('\n');
        config.push_str(package);
    }
    config
}

#[test]
fn an_accepting_edge_prints_nothing() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[
        cargo("api", "crates/api"),
        cargo("web", "crates/web"),
        plain("old", "crates/old"),
        plain("undeclared", "crates/undeclared"),
    ]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(warnings(&output).is_empty(), "{}", stderr(&output));
    assert!(notes(&output).is_empty(), "{}", stderr(&output));

    let output = run(fixture.path(), &["--package", "api", "--dry-run", "--json"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(json["dependents"], serde_json::json!([]));
}

#[test]
fn a_path_only_dependency_is_ignored() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = { path = \"../api\" }\n",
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(warnings(&output).is_empty(), "{}", stderr(&output));
    assert!(notes(&output).is_empty(), "{}", stderr(&output));
}

#[test]
fn a_rejecting_edge_prints_one_line() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
fn a_quoted_table_key_finds_the_dependency() {
    let mut fixture = common::Fixture::init().unwrap();
    let web = "[[version.packages]]\nname = \"web\"\npath = \"crates/web\"\n\n[version.packages.dependents]\nmanifest = \"crates/web/Cargo.toml\"\nname-key = \"package.name\"\ntables = ['dependencies[\"demo.api\"]']\nrequirement = \"cargo\"\n";
    let config = config(&[cargo("api", "crates/api"), web.to_owned()]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies.\"demo.api\"]\ndemo-api = { path = \"../api\", version = \"=1.0.0\" }\n",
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
            "warning: web crates/web/Cargo.toml: dependencies.demo.api.demo-api =1.0.0 excludes 1.1.0"
        ],
        "{}",
        stderr(&output)
    );
}

#[test]
fn json_mirrors_the_edges() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
fn npm_reports_edges_from_all_four_tables() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), npm("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/package.json",
                    "{\n  \"name\": \"web\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": { \"demo-api\": \"1.0.0\" },\n  \"devDependencies\": { \"demo-api\": \"1.0\" },\n  \"peerDependencies\": { \"demo-api\": \"=1.0.0\" },\n  \"optionalDependencies\": { \"demo-api\": \"~1.0.0\" }\n}\n",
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
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    let fields: Vec<&str> = json["dependents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        [
            "dependencies.demo-api",
            "devDependencies.demo-api",
            "peerDependencies.demo-api",
            "optionalDependencies.demo-api"
        ]
    );
    assert_eq!(json["dependents"][0]["requirement"], "1.0.0");
    assert_eq!(json["dependents"][1]["requirement"], "1.0");
}

#[test]
fn a_first_release_reports_every_rejecting_edge() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[
        cargo("api", "crates/api"),
        cargo("web", "crates/web"),
        npm("site", "crates/site"),
    ]);
    fixture
        .commit_files(
            "feat(api): start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
fn a_renamed_dependency_is_reported() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\napi-client = { package = \"demo-api\", path = \"../api\", version = \"=1.0.0\" }\n",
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
        ["warning: web crates/web/Cargo.toml: dependencies.api-client =1.0.0 excludes 1.1.0"],
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_inherited_edge_names_the_workspace_root() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[
        cargo_workspace("api", "crates/api"),
        cargo_workspace("web", "crates/web"),
    ]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
fn an_inherited_edge_without_a_workspace_requirement_is_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[
        cargo_workspace("api", "crates/api"),
        cargo_workspace("web", "crates/web"),
    ]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                ("Cargo.toml", "[workspace]\nmembers = [\"crates/api\", \"crates/web\"]\n"),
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
    assert_eq!(
        notes(&output),
        [
            "note: skipped crates/web/Cargo.toml `dependencies.demo-api`: no workspace requirement for `demo-api`"
        ],
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unreadable_dependent_is_skipped_with_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("broken", "crates/broken")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
fn an_unparsable_dependent_manifest_is_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package\nname = \"web\"\nversion = \"1.0.0\"\n",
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("note: skipped crates/web/Cargo.toml:"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_non_string_requirement_is_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), npm("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/package.json",
                    "{\n  \"name\": \"web\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": { \"demo-api\": 1 }\n}\n",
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        notes(&output),
        [
            "note: skipped crates/web/package.json `dependencies.demo-api`: requirement is not a string"
        ],
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unparsable_requirement_is_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                (
                    "crates/api/Cargo.toml",
                    "[package]\nname = \"demo-api\"\nversion = \"1.0.0\"\n",
                ),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"web\"\nversion = \"1.0.0\"\n\n[dependencies]\ndemo-api = \"not a version\"\n",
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        notes(&output),
        [
            "note: skipped crates/web/Cargo.toml `dependencies.demo-api`: cannot read requirement `not a version`"
        ],
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_released_package_without_a_section_disables_the_scan() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[plain("api", "crates/api"), cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(warnings(&output).is_empty(), "{}", stderr(&output));
    assert!(notes(&output).is_empty(), "{}", stderr(&output));
}

#[test]
fn a_dependent_without_a_section_is_skipped_silently() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api"), plain("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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

    let output = run(
        fixture.path(),
        &["--package", "api", "--dry-run", "--verbose"],
    )
    .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(warnings(&output).is_empty(), "{}", stderr(&output));
    assert!(notes(&output).is_empty(), "{}", stderr(&output));
}

#[test]
fn a_released_package_without_a_name_is_a_note() {
    let mut fixture = common::Fixture::init().unwrap();
    let config = config(&[cargo("api", "crates/api")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
                ("crates/api/Cargo.toml", "[package]\nversion = \"1.0.0\"\n"),
                ("crates/api/src/lib.rs", "pub fn a() {}\n"),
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
    assert_eq!(
        notes(&output),
        ["note: skipped crates/api/Cargo.toml: no `package.name`; dependents not checked"],
        "{}",
        stderr(&output)
    );
}

#[test]
fn the_report_does_not_change_the_exit_code() {
    let mut fixture = common::Fixture::init().unwrap();
    let api = format!(
        "{}\n[[version.packages.files]]\npath = \"crates/api/Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n",
        cargo("api", "crates/api")
    );
    let config = config(&[api, cargo("web", "crates/web")]);
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("conventions.toml", config.as_str()),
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
