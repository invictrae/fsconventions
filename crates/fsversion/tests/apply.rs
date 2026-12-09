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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn read(path: &Path) -> Result<String, Box<dyn Error>> {
    Ok(fs::read_to_string(path)?)
}

fn json(path: &Path) -> Result<serde_json::Value, Box<dyn Error>> {
    Ok(serde_json::from_str(&read(path)?)?)
}

/// A root package with a Cargo manifest and a lockfile at `v1.0.0`.
fn cargo_repository() -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "chore: start\n",
        1,
        &[
            (
                "conventions.toml",
                "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n\n[[version.packages.lockfiles]]\npath = \"Cargo.lock\"\nformat = \"toml\"\nkey = \"package.*.version\"\nwhere = { name = \"{package}\" }\nabsent = [\"source\"]\n",
            ),
            (
                "Cargo.toml",
                "# keep this comment\n[package]\nname = \"demo\"\nversion = \"1.0.0\" # keep in sync\nedition = \"2021\"\n",
            ),
            (
                "Cargo.lock",
                "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n",
            ),
            ("src/lib.rs", "pub fn a() {}\n"),
        ],
    )?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat: grow\n",
        2,
        &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
    )?;
    Ok(fixture)
}

/// A root npm package with both lockfile names at `v1.0.0`.
fn npm_repository() -> Result<common::Fixture, Box<dyn Error>> {
    let package =
        "{\n  \"name\": \"demo\",\n  \"version\": \"1.0.0\",\n  \"license\": \"MIT\"\n}\n";
    let lock = "{\n  \"name\": \"demo\",\n  \"version\": \"1.0.0\",\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"\": {\n      \"name\": \"demo\",\n      \"version\": \"1.0.0\"\n    },\n    \"node_modules/dep\": {\n      \"version\": \"2.0.0\"\n    }\n  }\n}\n";
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "chore: start\n",
        1,
        &[
            (
                "conventions.toml",
                "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"package.json\"\nformat = \"json\"\nkey = \"version\"\n\n[[version.packages.lockfiles]]\npath = \"package-lock.json\"\nformat = \"json\"\nkey = \"version\"\n\n[[version.packages.lockfiles]]\npath = \"package-lock.json\"\nformat = \"json\"\nkey = \"packages[\\\"{path}\\\"].version\"\n\n[[version.packages.lockfiles]]\npath = \"npm-shrinkwrap.json\"\nformat = \"json\"\nkey = \"version\"\n\n[[version.packages.lockfiles]]\npath = \"npm-shrinkwrap.json\"\nformat = \"json\"\nkey = \"packages[\\\"{path}\\\"].version\"\n",
            ),
            ("package.json", package),
            ("package-lock.json", lock),
            ("npm-shrinkwrap.json", lock),
            ("src/index.js", "export const a = 1;\n"),
        ],
    )?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat: grow\n",
        2,
        &[("src/index.js", "export const a = 2;\n")],
    )?;
    Ok(fixture)
}

fn regex_repository(files: &[(&str, &str)]) -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    let mut tree: Vec<(&str, &str)> = vec![("api/src/lib.rs", "pub fn api() {}\n")];
    tree.extend_from_slice(files);
    fixture.commit_files("chore: start\n", 1, &tree)?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat(api): grow\n",
        2,
        &[("api/src/lib.rs", "pub fn api() {}\npub fn grow() {}\n")],
    )?;
    fs::write(
        fixture.path().join("conventions.toml"),
        r#"
[[version.packages]]
name = "api"
path = "api"

[[version.packages.files]]
path = "api/version.go"
format = "regex"
regex = '''(?m)^const Version = "([0-9.]+)"$'''
"#,
    )?;
    Ok(fixture)
}

/// A root package at `v1.0.0` with one `feat` after the tag and no version target.
fn tag_only_repository() -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "chore: start\n",
        1,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
            ),
            ("src/lib.rs", "pub fn a() {}\n"),
        ],
    )?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat: grow\n",
        2,
        &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
    )?;
    Ok(fixture)
}

#[test]
fn toml_manifest_and_cargo_lock_receive_the_next_version() {
    let fixture = cargo_repository().unwrap();
    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let manifest = read(&fixture.path().join("Cargo.toml")).unwrap();
    assert!(manifest.contains("# keep this comment"), "{manifest}");
    assert!(manifest.contains("version = \"1.1.0\""), "{manifest}");
    assert!(manifest.contains("# keep in sync"), "{manifest}");
    assert!(manifest.contains("name = \"demo\""), "{manifest}");
    assert!(manifest.contains("edition = \"2021\""), "{manifest}");
    let lock = read(&fixture.path().join("Cargo.lock")).unwrap();
    assert!(
        lock.contains("[[package]]\nname = \"demo\"\nversion = \"1.1.0\""),
        "{lock}"
    );
    let diagnostics = stderr(&output);
    assert!(diagnostics.contains("wrote Cargo.toml"), "{diagnostics}");
    assert!(diagnostics.contains("wrote Cargo.lock"), "{diagnostics}");
}

#[test]
fn a_second_run_makes_no_writes() {
    let fixture = cargo_repository().unwrap();
    let first = run(fixture.path(), &[]).unwrap();
    assert!(first.status.success(), "{}", stderr(&first));
    let manifest = read(&fixture.path().join("Cargo.toml")).unwrap();
    let lock = read(&fixture.path().join("Cargo.lock")).unwrap();

    let second = run(fixture.path(), &[]).unwrap();
    assert!(second.status.success(), "{}", stderr(&second));
    assert!(!stderr(&second).contains("wrote"), "{}", stderr(&second));
    assert_eq!(read(&fixture.path().join("Cargo.toml")).unwrap(), manifest);
    assert_eq!(read(&fixture.path().join("Cargo.lock")).unwrap(), lock);
}

#[cfg(unix)]
#[test]
fn a_shared_repository_index_gets_group_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = with_identity(cargo_repository().unwrap()).unwrap();
    let config = fixture.path().join(".git/config");
    let mut text = fs::read_to_string(&config).unwrap_or_default();
    text.push_str("\n[core]\n\tsharedRepository = group\n");
    fs::write(&config, text).unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();
    assert!(output.status.success(), "{}", stderr(&output));

    let mode = fs::metadata(fixture.path().join(".git/index"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o600, 0o600, "{mode:o}");
    assert_eq!(mode & 0o060, 0o060, "{mode:o}");
}

#[test]
fn json_manifest_and_npm_lockfiles_are_re_emitted_canonically() {
    let fixture = npm_repository().unwrap();
    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let manifest = read(&fixture.path().join("package.json")).unwrap();
    assert_eq!(
        manifest,
        "{\n  \"name\": \"demo\",\n  \"version\": \"1.1.0\",\n  \"license\": \"MIT\"\n}\n"
    );
    for name in ["package-lock.json", "npm-shrinkwrap.json"] {
        let lock = json(&fixture.path().join(name)).unwrap();
        assert_eq!(lock["version"], "1.1.0", "{name}");
        assert_eq!(lock["packages"][""]["version"], "1.1.0", "{name}");
        assert_eq!(
            lock["packages"]["node_modules/dep"]["version"], "2.0.0",
            "{name}"
        );
    }
}

#[test]
fn npm_workspace_member_updates_only_its_lock_entry() {
    let mut fixture = common::Fixture::init().unwrap();
    let lock = "{\n  \"name\": \"root\",\n  \"version\": \"0.0.0\",\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"\": {\n      \"name\": \"root\",\n      \"version\": \"0.0.0\"\n    },\n    \"crates/api\": {\n      \"name\": \"api\",\n      \"version\": \"1.0.0\"\n    },\n    \"crates/web\": {\n      \"name\": \"web\",\n      \"version\": \"0.2.0\"\n    }\n  }\n}\n";
    fixture
        .commit_files(
            "chore: scaffold\n",
            1,
            &[
                (
                    "crates/api/package.json",
                    "{\n  \"name\": \"api\",\n  \"version\": \"1.0.0\"\n}\n",
                ),
                ("crates/api/src/index.js", "export const api = 1;\n"),
                ("package-lock.json", lock),
                ("npm-shrinkwrap.json", lock),
            ],
        )
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("crates/api/src/index.js", "export const api = 2;\n")],
        )
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[[version.packages]]\nname = \"api\"\npath = \"crates/api\"\n\n[[version.packages.files]]\npath = \"crates/api/package.json\"\nformat = \"json\"\nkey = \"version\"\n\n[[version.packages.lockfiles]]\npath = \"package-lock.json\"\nformat = \"json\"\nkey = \"packages[\\\"{path}\\\"].version\"\n\n[[version.packages.lockfiles]]\npath = \"npm-shrinkwrap.json\"\nformat = \"json\"\nkey = \"packages[\\\"{path}\\\"].version\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        json(&fixture.path().join("crates/api/package.json")).unwrap()["version"],
        "1.1.0"
    );
    for name in ["package-lock.json", "npm-shrinkwrap.json"] {
        let lock = json(&fixture.path().join(name)).unwrap();
        assert_eq!(lock["packages"]["crates/api"]["version"], "1.1.0", "{name}");
        assert_eq!(lock["version"], "0.0.0", "{name}");
        assert_eq!(lock["packages"][""]["version"], "0.0.0", "{name}");
        assert_eq!(lock["packages"]["crates/web"]["version"], "0.2.0", "{name}");
    }
}

/// A root package at `v1.0.0` with one `feat` after the tag and the given config and files.
fn lockfile_repository(
    conventions: &str,
    files: &[(&str, &str)],
) -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    let mut tree: Vec<(&str, &str)> = vec![("src/lib.rs", "pub fn a() {}\n")];
    tree.extend_from_slice(files);
    fixture.commit_files("chore: start\n", 1, &tree)?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat: grow\n",
        2,
        &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
    )?;
    fs::write(fixture.path().join("conventions.toml"), conventions)?;
    Ok(fixture)
}

const CARGO_LOCK_RULE: &str = "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.lockfiles]]\npath = \"Cargo.lock\"\nformat = \"toml\"\nkey = \"package.*.version\"\nwhere = { name = \"{package}\" }\nabsent = [\"source\"]\n";

#[test]
fn a_cargo_lock_rule_updates_only_the_matching_entry() {
    let lock = "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"demo\"\nversion = \"0.9.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"other\"\nversion = \"2.0.0\"\n";
    let fixture = lockfile_repository(CARGO_LOCK_RULE, &[("Cargo.lock", lock)]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let updated = read(&fixture.path().join("Cargo.lock")).unwrap();
    assert!(
        updated.contains("name = \"demo\"\nversion = \"1.1.0\""),
        "{updated}"
    );
    assert!(
        updated.contains("name = \"demo\"\nversion = \"0.9.0\"\nsource ="),
        "{updated}"
    );
    assert!(
        updated.contains("name = \"other\"\nversion = \"2.0.0\""),
        "{updated}"
    );
}

#[test]
fn a_shared_lockfile_is_written_once() {
    let lock = "{\n  \"name\": \"demo\",\n  \"version\": \"1.0.0\",\n  \"lockfileVersion\": 3,\n  \"packages\": {\n    \"\": {\n      \"name\": \"demo\",\n      \"version\": \"1.0.0\"\n    }\n  }\n}\n";
    let conventions = "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.lockfiles]]\npath = \"package-lock.json\"\nformat = \"json\"\nkey = \"version\"\n\n[[version.packages.lockfiles]]\npath = \"package-lock.json\"\nformat = \"json\"\nkey = \"packages[\\\"{path}\\\"].version\"\n";
    let fixture = lockfile_repository(conventions, &[("package-lock.json", lock)]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let updated = json(&fixture.path().join("package-lock.json")).unwrap();
    assert_eq!(updated["version"], "1.1.0");
    assert_eq!(updated["packages"][""]["version"], "1.1.0");
    let diagnostics = stderr(&output);
    assert_eq!(
        diagnostics.matches("wrote package-lock.json").count(),
        1,
        "{diagnostics}"
    );
}

#[test]
fn a_missing_lockfile_exits_one() {
    let fixture = lockfile_repository(CARGO_LOCK_RULE, &[]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("lockfile `Cargo.lock` does not exist"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unparsable_lockfile_exits_one() {
    let fixture =
        lockfile_repository(CARGO_LOCK_RULE, &[("Cargo.lock", "not = [valid\n")]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("`Cargo.lock` is not valid TOML"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unparsable_json_lockfile_exits_one() {
    let conventions = "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.lockfiles]]\npath = \"package-lock.json\"\nformat = \"json\"\nkey = \"version\"\n";
    let fixture =
        lockfile_repository(conventions, &[("package-lock.json", "{ not json\n")]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("`package-lock.json` is not valid JSON"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_lockfile_rule_with_no_match_exits_one() {
    let lock = "version = 4\n\n[[package]]\nname = \"other\"\nversion = \"1.0.0\"\n";
    let fixture = lockfile_repository(CARGO_LOCK_RULE, &[("Cargo.lock", lock)]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("lockfile `Cargo.lock` has no entry matching `package.*.version`"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_lockfile_rule_matching_several_entries_exits_one() {
    let lock = "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"demo\"\nversion = \"0.9.0\"\n";
    let fixture = lockfile_repository(CARGO_LOCK_RULE, &[("Cargo.lock", lock)]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains(
            "lockfile `Cargo.lock` matches 2 entries for `package.*.version`; expected 1"
        ),
        "{}",
        stderr(&output)
    );
}

#[test]
fn write_version_false_writes_neither_targets_nor_lockfiles() {
    let lock = "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n";
    let conventions = "[version]\nwrite-version = false\n\n[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n\n[[version.packages.lockfiles]]\npath = \"Cargo.lock\"\nformat = \"toml\"\nkey = \"package.*.version\"\nwhere = { name = \"{package}\" }\n";
    let fixture = lockfile_repository(
        conventions,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
            ),
            ("Cargo.lock", lock),
        ],
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        read(&fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
    assert_eq!(read(&fixture.path().join("Cargo.lock")).unwrap(), lock);
    assert!(!stderr(&output).contains("wrote"), "{}", stderr(&output));
}

#[test]
fn a_tags_only_package_with_a_lockfile_rule_updates_the_lockfile() {
    let lock = "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n";
    let fixture = lockfile_repository(CARGO_LOCK_RULE, &[("Cargo.lock", lock)]).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        read(&fixture.path().join("Cargo.lock"))
            .unwrap()
            .contains("name = \"demo\"\nversion = \"1.1.0\"")
    );
}

#[test]
fn a_regex_target_replaces_only_the_captured_span() {
    let fixture = regex_repository(&[(
        "api/version.go",
        "package api\n\nconst Version = \"1.0.0\"\n\nfunc Name() string { return \"1.0.0\" }\n",
    )])
    .unwrap();
    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        read(&fixture.path().join("api/version.go")).unwrap(),
        "package api\n\nconst Version = \"1.1.0\"\n\nfunc Name() string { return \"1.0.0\" }\n"
    );
}

#[test]
fn disagreeing_targets_fail_before_any_write() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                (
                    "api/pyproject.toml",
                    "[project]\nname = \"api\"\nversion = \"1.2.3\"\n",
                ),
                ("api/version.go", "const Version = \"1.4.0\"\n"),
                ("api/src/lib.rs", "pub fn api() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("v1.2.3", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("api/src/lib.rs", "pub fn api() {}\npub fn grow() {}\n")],
        )
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        r#"
[[version.packages]]
name = "api"
path = "api"

[[version.packages.files]]
path = "api/pyproject.toml"
format = "toml"
key = "project.version"

[[version.packages.files]]
path = "api/version.go"
format = "regex"
regex = '''(?m)^const Version = "([0-9.]+)"$'''
"#,
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(diagnostics.contains("1.4.0"), "{diagnostics}");
    assert!(diagnostics.contains("1.2.3"), "{diagnostics}");
    assert!(diagnostics.contains("1.3.0"), "{diagnostics}");
    assert_eq!(
        read(&fixture.path().join("api/pyproject.toml")).unwrap(),
        "[project]\nname = \"api\"\nversion = \"1.2.3\"\n"
    );
    assert_eq!(
        read(&fixture.path().join("api/version.go")).unwrap(),
        "const Version = \"1.4.0\"\n"
    );
}

#[test]
fn a_missing_version_target_exits_one() {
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

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(diagnostics.contains("api/Cargo.toml"), "{diagnostics}");
}

#[test]
fn a_regex_target_that_does_not_match_exits_one() {
    let fixture = regex_repository(&[("api/version.go", "const Version = \"1.0.0\"\n")]).unwrap();
    fs::write(
        fixture.path().join("api/version.go"),
        "const Other = \"1.0.0\"\n",
    )
    .unwrap();
    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(diagnostics.contains("does not match"), "{diagnostics}");
    assert!(diagnostics.contains("api/version.go"), "{diagnostics}");
}

#[test]
fn a_regex_target_that_matches_twice_exits_one() {
    let fixture = regex_repository(&[(
        "api/version.go",
        "const Version = \"1.0.0\"\nconst Version = \"1.0.0\"\n",
    )])
    .unwrap();
    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(diagnostics.contains("more than once"), "{diagnostics}");
}

#[test]
fn write_version_false_leaves_versions_alone_and_still_completes() {
    let fixture = cargo_repository().unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[version]\nwrite-version = false\n",
    )
    .unwrap();
    let manifest = read(&fixture.path().join("Cargo.toml")).unwrap();
    let lock = read(&fixture.path().join("Cargo.lock")).unwrap();

    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(read(&fixture.path().join("Cargo.toml")).unwrap(), manifest);
    assert_eq!(read(&fixture.path().join("Cargo.lock")).unwrap(), lock);
    let changelog = read(&fixture.path().join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [1.1.0] - "), "{changelog}");
}

#[test]
fn a_package_without_targets_releases_from_tags_alone() {
    let fixture = tag_only_repository().unwrap();
    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        read(&fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
    assert!(!fixture.path().join("CHANGELOG.md").exists());
    assert!(!stderr(&output).contains("wrote"), "{}", stderr(&output));
}

fn json_target_repository(contents: &str, key: &str) -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "chore: start\n",
        1,
        &[
            ("api/src/lib.rs", "pub fn api() {}\n"),
            ("api/versions.json", contents),
        ],
    )?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat(api): grow\n",
        2,
        &[("api/src/lib.rs", "pub fn api() {}\npub fn grow() {}\n")],
    )?;
    fs::write(
        fixture.path().join("conventions.toml"),
        format!(
            "[[version.packages]]\nname = \"api\"\npath = \"api\"\n\n[[version.packages.files]]\npath = \"api/versions.json\"\nformat = \"json\"\nkey = '{key}'\n"
        ),
    )?;
    Ok(fixture)
}

#[test]
fn a_quoted_key_segment_addresses_the_intended_entry() {
    let fixture = json_target_repository(
        "{\n  \"packages\": {\n    \"\": {\n      \"version\": \"1.0.0\"\n    },\n    \"api\": {\n      \"version\": \"0.5.0\"\n    }\n  }\n}\n",
        "packages[\"\"].version",
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let versions = json(&fixture.path().join("api/versions.json")).unwrap();
    assert_eq!(versions["packages"][""]["version"], "1.1.0");
    assert_eq!(versions["packages"]["api"]["version"], "0.5.0");
}

#[test]
fn a_virtual_workspace_without_targets_releases_from_tags_alone() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                ("Cargo.toml", "[workspace]\nmembers = []\n"),
                (
                    "Cargo.lock",
                    "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n",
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
    let manifest = read(&fixture.path().join("Cargo.toml")).unwrap();
    let lock = read(&fixture.path().join("Cargo.lock")).unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(read(&fixture.path().join("Cargo.toml")).unwrap(), manifest);
    assert_eq!(read(&fixture.path().join("Cargo.lock")).unwrap(), lock);
}

#[test]
fn a_wildcard_matching_one_entry_is_rewritten() {
    let fixture = json_target_repository(
        "{\n  \"packages\": {\n    \"only\": {\n      \"version\": \"1.0.0\"\n    }\n  }\n}\n",
        "packages.*.version",
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let versions = json(&fixture.path().join("api/versions.json")).unwrap();
    assert_eq!(versions["packages"]["only"]["version"], "1.1.0");
}

#[test]
fn a_wildcard_matching_several_entries_exits_one() {
    let contents = "{\n  \"packages\": {\n    \"a\": {\n      \"version\": \"1.0.0\"\n    },\n    \"b\": {\n      \"version\": \"1.0.0\"\n    }\n  }\n}\n";
    let fixture = json_target_repository(contents, "packages.*.version").unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("matches 2 entries for `packages.*.version`; expected 1"),
        "{diagnostics}"
    );
    assert_eq!(
        read(&fixture.path().join("api/versions.json")).unwrap(),
        contents
    );
}

#[test]
fn a_missing_changelog_is_created_with_the_standard_header() {
    let fixture = tag_only_repository().unwrap();
    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let changelog = read(&fixture.path().join("CHANGELOG.md")).unwrap();
    assert!(changelog.starts_with("# Changelog\n\n"), "{changelog}");
    assert!(
        changelog.contains("The format is based on [Keep a Changelog]"),
        "{changelog}"
    );
    assert!(changelog.contains("\n\n## [1.1.0] - "), "{changelog}");
    assert!(changelog.contains("\n### Added\n\n- grow ("), "{changelog}");
}

#[test]
fn an_existing_section_for_the_next_version_is_left_alone() {
    let fixture = tag_only_repository().unwrap();
    let existing = "## [1.1.0] - 2020-01-01\n\n### Added\n\n- hand written\n";
    fs::write(fixture.path().join("CHANGELOG.md"), existing).unwrap();

    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        read(&fixture.path().join("CHANGELOG.md")).unwrap(),
        existing
    );
    assert!(
        stderr(&output).contains("already has a section for 1.1.0"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_empty_unreleased_section_is_retitled_and_filled() {
    let fixture = tag_only_repository().unwrap();
    fs::write(
        fixture.path().join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n## [1.0.0] - 2020-01-01\n\n- old release\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let changelog = read(&fixture.path().join("CHANGELOG.md")).unwrap();
    assert!(!changelog.contains("[Unreleased]"), "{changelog}");
    assert!(changelog.contains("## [1.1.0] - "), "{changelog}");
    assert!(changelog.contains("### Added"), "{changelog}");
    assert!(changelog.contains("- grow ("), "{changelog}");
    assert!(changelog.contains("## [1.0.0] - 2020-01-01"), "{changelog}");
    assert!(changelog.contains("- old release"), "{changelog}");
    let next = changelog.find("## [1.1.0]").unwrap_or_default();
    let previous = changelog.find("## [1.0.0]").unwrap_or_default();
    assert!(next < previous, "{changelog}");
}

#[test]
fn a_filled_unreleased_section_keeps_its_body() {
    let fixture = tag_only_repository().unwrap();
    fs::write(
        fixture.path().join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n### Added\n\n- written by hand\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let changelog = read(&fixture.path().join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [1.1.0] - "), "{changelog}");
    assert!(changelog.contains("- written by hand"), "{changelog}");
    assert!(!changelog.contains("- grow ("), "{changelog}");
}

#[test]
fn a_new_section_goes_above_the_newest_released_heading() {
    let fixture = tag_only_repository().unwrap();
    fs::write(
        fixture.path().join("CHANGELOG.md"),
        "# Changelog\n\n## [1.0.0] - 2020-01-01\n\n### Added\n\n- old release\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let changelog = read(&fixture.path().join("CHANGELOG.md")).unwrap();
    let next = changelog.find("## [1.1.0]").unwrap_or_default();
    let previous = changelog.find("## [1.0.0]").unwrap_or_default();
    assert!(next < previous, "{changelog}");
    assert!(changelog.contains("- old release"), "{changelog}");
    assert!(changelog.starts_with("# Changelog\n\n"), "{changelog}");
}

#[test]
fn a_validation_failure_names_completed_and_remaining_steps() {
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

    let output = run(fixture.path(), &["--changelog"]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("completed steps: none"),
        "{diagnostics}"
    );
    assert!(
        diagnostics.contains("remaining: version, changelog"),
        "{diagnostics}"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_changelog_write_keeps_the_version_write() {
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[("api/version.go", "const Version = \"1.0.0\"\n")],
        )
        .unwrap();
    fixture.tag("v1.0.0", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[(
                "api/version.go",
                "const Version = \"1.0.0\"\n\nfunc Grow() {}\n",
            )],
        )
        .unwrap();
    fs::create_dir_all(fixture.path().join("docs")).unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        r#"
[[version.packages]]
name = "api"
path = "api"
changelog = "docs/CHANGELOG.md"

[[version.packages.files]]
path = "api/version.go"
format = "regex"
regex = '''(?m)^const Version = "([0-9.]+)"$'''
"#,
    )
    .unwrap();
    let docs = fixture.path().join("docs");
    fs::set_permissions(&docs, fs::Permissions::from_mode(0o555)).unwrap();

    let output = run(fixture.path(), &["--changelog"]);

    fs::set_permissions(&docs, fs::Permissions::from_mode(0o755)).unwrap();
    let output = output.unwrap();
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("completed steps: version; remaining: changelog"),
        "{diagnostics}"
    );
    assert!(
        read(&fixture.path().join("api/version.go"))
            .unwrap()
            .contains("Version = \"1.1.0\""),
        "the version write was lost"
    );
}

#[test]
fn a_partially_written_release_resumes() {
    let mut fixture = common::Fixture::init().unwrap();
    fixture
        .commit_files(
            "chore: start\n",
            1,
            &[
                (
                    "api/pyproject.toml",
                    "[project]\nname = \"api\"\nversion = \"1.2.3\"\n",
                ),
                ("api/version.go", "const Version = \"1.2.3\"\n"),
                ("api/src/lib.rs", "pub fn api() {}\n"),
            ],
        )
        .unwrap();
    fixture.tag("v1.2.3", 1).unwrap();
    fixture
        .commit_files(
            "feat(api): grow\n",
            2,
            &[("api/src/lib.rs", "pub fn api() {}\npub fn grow() {}\n")],
        )
        .unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        r#"
[[version.packages]]
name = "api"
path = "api"

[[version.packages.files]]
path = "api/pyproject.toml"
format = "toml"
key = "project.version"

[[version.packages.files]]
path = "api/version.go"
format = "regex"
regex = '''(?m)^const Version = "([0-9.]+)"$'''
"#,
    )
    .unwrap();
    fs::write(
        fixture.path().join("api/pyproject.toml"),
        "[project]\nname = \"api\"\nversion = \"1.3.0\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &[]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        read(&fixture.path().join("api/version.go")).unwrap(),
        "const Version = \"1.3.0\"\n"
    );
    assert!(stderr(&output).contains("wrote api/version.go"));
}

/// A root package named `demo` with a Cargo manifest and a lockfile at `v1.0.0`.
fn release_repository() -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "chore: start\n",
        1,
        &[
            (
                "conventions.toml",
                "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n",
            ),
            (
                "Cargo.toml",
                "# keep this comment\n[package]\nname = \"demo\"\nversion = \"1.0.0\" # keep in sync\nedition = \"2021\"\n",
            ),
            (
                "Cargo.lock",
                "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n",
            ),
            ("src/lib.rs", "pub fn a() {}\n"),
        ],
    )?;
    fixture.tag("v1.0.0", 1)?;
    fixture.commit_files(
        "feat: grow\n",
        2,
        &[("src/lib.rs", "pub fn a() {}\npub fn b() {}\n")],
    )?;
    Ok(fixture)
}

fn with_identity(fixture: common::Fixture) -> Result<common::Fixture, Box<dyn Error>> {
    fixture.config("[user]\n\tname = Release Bot\n\temail = bot@example.com\n")?;
    Ok(fixture)
}

fn head(fixture: &common::Fixture) -> Result<gix::ObjectId, Box<dyn Error>> {
    Ok(fixture.repo()?.head_id()?.detach())
}

#[test]
fn commit_creates_one_release_commit_with_the_configured_identity() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    let parent = head(&fixture).unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let repo = fixture.repo().unwrap();
    let commit = repo.head_commit().unwrap();
    assert_eq!(
        commit.message_raw().unwrap().to_string(),
        "chore(release): demo 1.0.0 -> 1.1.0\n"
    );
    assert_eq!(
        commit.parent_ids().map(gix::Id::detach).collect::<Vec<_>>(),
        vec![parent]
    );
    let author = commit.author().unwrap();
    assert_eq!(author.name.to_string(), "Release Bot");
    assert_eq!(author.email.to_string(), "bot@example.com");
    let committer = commit.committer().unwrap();
    assert_eq!(committer.name.to_string(), "Release Bot");
    let entry = commit
        .tree()
        .unwrap()
        .lookup_entry_by_path("Cargo.toml")
        .unwrap()
        .unwrap();
    let blob = repo.find_blob(entry.object_id()).unwrap();
    assert!(
        String::from_utf8_lossy(&blob.data).contains("version = \"1.1.0\""),
        "{}",
        String::from_utf8_lossy(&blob.data)
    );
    assert!(
        stderr(&output).contains("committed "),
        "{}",
        stderr(&output)
    );
}

#[test]
fn tag_is_annotated_and_carries_the_package_and_version() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();

    let output = run(fixture.path(), &["--commit", "--tag"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let repo = fixture.repo().unwrap();
    let head = repo.head_id().unwrap().detach();
    let id = repo.rev_parse_single("refs/tags/v1.1.0").unwrap().detach();
    let tag = repo.find_tag(id).unwrap();
    assert_eq!(tag.target_id().unwrap().detach(), head);
    assert_eq!(tag.decode().unwrap().message.to_string(), "demo 1.1.0\n");
    assert!(
        stderr(&output).contains("tagged v1.1.0"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn tag_without_commit_exits_two() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();

    let output = run(fixture.path(), &["--tag"]).unwrap();

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("--tag requires --commit"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_config_disabled_step_makes_its_flag_exit_two() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fs::write(
        fixture.path().join("conventions.toml"),
        "[version]\ncommit = false\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("version.commit"),
        "{}",
        stderr(&output)
    );

    fs::write(
        fixture.path().join("conventions.toml"),
        "[version]\ntag = false\n",
    )
    .unwrap();
    let output = run(fixture.path(), &["--commit", "--tag"]).unwrap();
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("version.tag"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_moved_head_fails_the_commit_step() {
    let mut fixture = with_identity(release_repository().unwrap()).unwrap();
    let loaded = fsconventions::load(fixture.path(), None).unwrap();
    let packages = loaded.packages().unwrap();
    let repository = fschangelog::Repository::discover(fixture.path()).unwrap();
    let plan = fsversion::plan(
        &repository,
        &loaded,
        &packages[0],
        fsversion::Request {
            steps: vec![fsversion::Step::Commit],
            ..Default::default()
        },
    )
    .unwrap();
    fixture
        .commit_files(
            "fix: land meanwhile\n",
            3,
            &[(
                "src/lib.rs",
                "pub fn a() {}\npub fn b() {}\npub fn c() {}\n",
            )],
        )
        .unwrap();

    let failure = fsversion::apply(
        &repository,
        &loaded,
        &packages[0],
        &plan,
        false,
        &mut |_| {},
    )
    .unwrap_err();

    assert_eq!(failure.code(), 1);
    assert!(
        failure.message().contains("HEAD moved"),
        "{}",
        failure.message()
    );
}

#[test]
fn an_existing_target_tag_fails_before_any_write() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    let stray = fixture.stray_commit("chore: elsewhere\n", 5).unwrap();
    fixture.tag_object("v1.1.0", stray, 5).unwrap();
    let before = head(&fixture).unwrap();

    let output = run(fixture.path(), &["--commit", "--tag"]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("already exists"),
        "{}",
        stderr(&output)
    );
    assert!(
        read(&fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
    assert_eq!(head(&fixture).unwrap(), before);
}

#[test]
fn a_dirty_path_outside_the_release_paths_exits_one() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    let before = head(&fixture).unwrap();
    fs::write(
        fixture.path().join("src/lib.rs"),
        "pub fn a() {}\npub fn b() {}\npub fn c() {}\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("src/lib.rs"),
        "{}",
        stderr(&output)
    );
    assert_eq!(head(&fixture).unwrap(), before);
    assert!(
        read(&fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
}

#[test]
fn a_dirty_owned_path_is_noted_and_committed() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fs::write(
        fixture.path().join("Cargo.toml"),
        "# local edit\n[package]\nname = \"demo\"\nversion = \"1.0.0\" # keep in sync\nedition = \"2021\"\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("Cargo.toml has uncommitted changes"),
        "{}",
        stderr(&output)
    );
    let repo = fixture.repo().unwrap();
    let commit = repo.head_commit().unwrap();
    let entry = commit
        .tree()
        .unwrap()
        .lookup_entry_by_path("Cargo.toml")
        .unwrap()
        .unwrap();
    let blob = repo.find_blob(entry.object_id()).unwrap();
    let manifest = String::from_utf8_lossy(&blob.data);
    assert!(manifest.starts_with("# local edit\n"), "{manifest}");
    assert!(manifest.contains("version = \"1.1.0\""), "{manifest}");
}

#[test]
fn a_dirty_changelog_without_the_changelog_step_exits_one() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fs::write(
        fixture.path().join("CHANGELOG.md"),
        "# Changelog\n\n## [1.0.0] - 2020-01-01\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("uncommitted changes outside the release paths: CHANGELOG.md"),
        "{}",
        stderr(&output)
    );
    assert!(
        read(&fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
}

#[test]
fn a_dirty_changelog_with_the_changelog_step_is_noted_and_committed() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fs::write(
        fixture.path().join("CHANGELOG.md"),
        "# Changelog\n\n## [1.0.0] - 2020-01-01\n",
    )
    .unwrap();

    let output = run(fixture.path(), &["--changelog", "--commit"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("note: CHANGELOG.md has uncommitted changes (release-owned)"),
        "{}",
        stderr(&output)
    );
    let changelog = read(&fixture.path().join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [1.1.0] - "), "{changelog}");
    assert!(changelog.contains("## [1.0.0] - 2020-01-01"), "{changelog}");
}

#[test]
fn a_dirty_owned_lockfile_is_noted_and_committed() {
    let fixture = with_identity(cargo_repository().unwrap()).unwrap();
    let lock = read(&fixture.path().join("Cargo.lock")).unwrap();
    fs::write(
        fixture.path().join("Cargo.lock"),
        format!("{lock}\n# local edit\n"),
    )
    .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("note: Cargo.lock has uncommitted changes (release-owned)"),
        "{}",
        stderr(&output)
    );
    assert!(
        read(&fixture.path().join("Cargo.lock"))
            .unwrap()
            .contains("name = \"demo\"\nversion = \"1.1.0\"")
    );
}

#[test]
fn a_dirty_lockfile_is_outside_the_release_paths_when_write_version_is_false() {
    let mut fixture = with_identity(cargo_repository().unwrap()).unwrap();
    let conventions = read(&fixture.path().join("conventions.toml")).unwrap();
    fixture
        .commit_files(
            "chore: stop writing versions\n",
            3,
            &[(
                "conventions.toml",
                format!("[version]\nwrite-version = false\n\n{conventions}").as_str(),
            )],
        )
        .unwrap();
    let lock = read(&fixture.path().join("Cargo.lock")).unwrap();
    fs::write(
        fixture.path().join("Cargo.lock"),
        format!("{lock}\n# local edit\n"),
    )
    .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("uncommitted changes outside the release paths: Cargo.lock"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_staged_path_outside_the_release_paths_exits_one() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fixture
        .stage(
            "src/lib.rs",
            "pub fn a() {}\npub fn b() {}\npub fn staged() {}\n",
        )
        .unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("staged changes outside the release paths: src/lib.rs"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn commit_signing_follows_the_git_configuration() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fixture
        .config("[commit]\n\tgpgSign = true\n[gpg]\n\tprogram = /nonexistent/gpg-that-is-not-installed\n")
        .unwrap();
    let before = head(&fixture).unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(head(&fixture).unwrap(), before);
}

#[test]
fn tag_signing_follows_the_git_configuration() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    fixture
        .config(
            "[tag]\n\tgpgSign = true\n[gpg]\n\tprogram = /nonexistent/gpg-that-is-not-installed\n",
        )
        .unwrap();

    let output = run(fixture.path(), &["--commit", "--tag"]).unwrap();

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("wrote Cargo.toml"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.path().join(".git/refs/tags/v1.1.0").exists());
}

#[test]
fn a_rerun_after_a_failed_tag_completes_without_duplicating_the_commit() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    let lock = fixture.path().join(".git/refs/tags/v1.1.0.lock");
    fs::write(&lock, "").unwrap();

    let first = run(fixture.path(), &["--commit", "--tag"]).unwrap();

    assert_eq!(first.status.code(), Some(3), "{}", stderr(&first));
    fs::remove_file(&lock).unwrap();
    let second = run(fixture.path(), &["--commit", "--tag"]).unwrap();
    assert!(second.status.success(), "{}", stderr(&second));
    let repo = fixture.repo().unwrap();
    let head = repo.head_id().unwrap().detach();
    let history: Vec<String> = repo
        .rev_walk([head])
        .all()
        .unwrap()
        .map(|info| info.unwrap().id.to_string())
        .collect();
    assert_eq!(history.len(), 3, "{history:?}");
    assert_eq!(
        repo.head_commit()
            .unwrap()
            .message_raw()
            .unwrap()
            .to_string(),
        "chore(release): demo 1.0.0 -> 1.1.0\n"
    );
    let id = repo.rev_parse_single("refs/tags/v1.1.0").unwrap().detach();
    assert_eq!(
        repo.find_tag(id).unwrap().target_id().unwrap().detach(),
        head
    );
}

#[test]
fn dry_run_reports_the_commit_and_tag_without_writing() {
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    let before = head(&fixture).unwrap();

    let output = run(fixture.path(), &["--commit", "--tag", "--dry-run"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("would commit chore(release): demo 1.0.0 -> 1.1.0"),
        "{diagnostics}"
    );
    assert!(diagnostics.contains("would tag v1.1.0"), "{diagnostics}");
    assert_eq!(head(&fixture).unwrap(), before);
    assert!(!fixture.path().join(".git/refs/tags/v1.1.0").exists());
}

#[cfg(unix)]
#[test]
fn the_release_commit_runs_no_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = with_identity(release_repository().unwrap()).unwrap();
    let hook = fixture.path().join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    let mut permissions = fs::metadata(&hook).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&hook, permissions).unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
}

/// A root package at `demo` with no tag, so the next version is the first one.
fn first_release_repository() -> Result<common::Fixture, Box<dyn Error>> {
    let mut fixture = common::Fixture::init()?;
    fixture.commit_files(
        "feat: start\n",
        1,
        &[
            (
                "conventions.toml",
                "[[version.packages]]\nname = \"demo\"\npath = \"\"\n\n[[version.packages.files]]\npath = \"Cargo.toml\"\nformat = \"toml\"\nkey = \"package.version\"\n",
            ),
            (
                "Cargo.toml",
                "[package]\nname = \"demo\"\nversion = \"0.0.1\"\nedition = \"2021\"\n",
            ),
            ("src/lib.rs", "pub fn a() {}\n"),
        ],
    )?;
    Ok(fixture)
}

fn run_with_empty_global_config(directory: &Path, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    let global = tempfile::tempdir()?;
    let config = global.path().join("gitconfig");
    fs::write(&config, "")?;
    Ok(Command::new(env!("CARGO_BIN_EXE_fsversion"))
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", &config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()?)
}

#[test]
fn a_first_release_commits_the_package_and_version() {
    let fixture = with_identity(first_release_repository().unwrap()).unwrap();

    let output = run(fixture.path(), &["--commit"]).unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    let repo = fixture.repo().unwrap();
    assert_eq!(
        repo.head_commit()
            .unwrap()
            .message_raw()
            .unwrap()
            .to_string(),
        "chore(release): demo 0.1.0\n"
    );
}

#[test]
fn a_missing_identity_fails_before_writing_and_in_dry_run() {
    let fixture = release_repository().unwrap();

    let dry = run_with_empty_global_config(fixture.path(), &["--commit", "--dry-run"]).unwrap();
    assert_eq!(dry.status.code(), Some(3), "{}", stderr(&dry));
    assert!(stderr(&dry).contains("user.name"), "{}", stderr(&dry));

    let real = run_with_empty_global_config(fixture.path(), &["--commit"]).unwrap();
    assert_eq!(real.status.code(), Some(3), "{}", stderr(&real));
    assert!(
        read(&fixture.path().join("Cargo.toml"))
            .unwrap()
            .contains("version = \"1.0.0\""),
        "the version files must be untouched"
    );
}
