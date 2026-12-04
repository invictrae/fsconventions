use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn worktree() -> std::io::Result<tempfile::TempDir> {
    let directory = tempfile::tempdir()?;
    fs::create_dir(directory.path().join(".git"))?;
    Ok(directory)
}

fn run(cwd: &Path, args: &[&str], stdin: Option<&str>) -> std::io::Result<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fscommit"));
    command
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(input) = stdin {
        command.stdin(Stdio::piped());
        let mut child = command.spawn()?;
        let pipe = child
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::other("child stdin is unavailable"))?;
        pipe.write_all(input.as_bytes())?;
        child.wait_with_output()
    } else {
        command.stdin(Stdio::null());
        command.output()
    }
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn valid_inline_message_is_silent() {
    let directory = worktree().unwrap();
    let output = run(directory.path(), &["-m", "feat: add parser"], None).unwrap();
    assert_eq!(code(&output), 0);
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "");
}

#[test]
fn invalid_inline_message_prints_a_location() {
    let directory = worktree().unwrap();
    let output = run(directory.path(), &["-m", "not conventional"], None).unwrap();
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("<message>:1:4: header-format:"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn stdin_is_a_message_source() {
    let directory = worktree().unwrap();
    let passing = run(directory.path(), &[], Some("feat: add parser\n")).unwrap();
    assert_eq!(code(&passing), 0);

    let failing = run(directory.path(), &[], Some("bad\n")).unwrap();
    assert_eq!(code(&failing), 1);
    assert!(
        stderr(&failing).contains("<stdin>:1:4: header-format:"),
        "{}",
        stderr(&failing)
    );
}

#[test]
fn edit_strips_comments_and_the_scissors_section() {
    let directory = worktree().unwrap();
    let path = directory.path().join("COMMIT_EDITMSG");
    fs::write(
        &path,
        "# Please enter the commit message\nfeat: add parser\n\n# body comment\n# ------------------------ >8 ------------------------\nnot a message\n",
    )
    .unwrap();
    let output = run(directory.path(), &["--edit", path.to_str().unwrap()], None).unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

#[test]
fn edit_reports_violations_with_the_file_label() {
    let directory = worktree().unwrap();
    let path = directory.path().join("COMMIT_EDITMSG");
    fs::write(&path, "wip: x\n").unwrap();
    let output = run(directory.path(), &["--edit", path.to_str().unwrap()], None).unwrap();
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains(&format!("{}:1:1: type-enum:", path.display())),
        "{}",
        stderr(&output)
    );
}

#[test]
fn exactly_one_source_is_allowed() {
    let directory = worktree().unwrap();
    let output = run(
        directory.path(),
        &["-m", "feat: x", "--edit", "COMMIT_EDITMSG"],
        None,
    )
    .unwrap();
    assert_eq!(code(&output), 2);
}

#[test]
fn unknown_options_are_malformed_invocations() {
    let directory = worktree().unwrap();
    let output = run(directory.path(), &["--nope"], None).unwrap();
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("unknown option"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn config_discovery_walks_up_to_the_worktree_root() {
    let directory = worktree().unwrap();
    fs::create_dir(directory.path().join("sub")).unwrap();
    fs::write(
        directory.path().join("conventions.toml"),
        "[commit]\ntypes = [\"feat\"]\n",
    )
    .unwrap();
    let output = run(&directory.path().join("sub"), &["-m", "fix: x"], None).unwrap();
    assert_eq!(code(&output), 1);
    assert!(stderr(&output).contains("type-enum"), "{}", stderr(&output));
}

#[test]
fn unknown_config_keys_name_the_path() {
    let directory = worktree().unwrap();
    fs::write(
        directory.path().join("conventions.toml"),
        "[commit]\nheader-lenght = 72\n",
    )
    .unwrap();
    let output = run(directory.path(), &["-m", "feat: x"], None).unwrap();
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("commit.header-lenght"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn configured_lengths_apply() {
    let directory = worktree().unwrap();
    fs::write(
        directory.path().join("conventions.toml"),
        "[commit]\nheader-length = 10\n",
    )
    .unwrap();
    let output = run(directory.path(), &["-m", "feat: slightly long"], None).unwrap();
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("header-length"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn empty_scope_is_configurable_but_whitespace_is_not() {
    let directory = worktree().unwrap();
    let rejected = run(directory.path(), &["-m", "feat(): x"], None).unwrap();
    assert_eq!(code(&rejected), 1);
    assert!(
        stderr(&rejected).contains("scope-empty"),
        "{}",
        stderr(&rejected)
    );

    fs::write(
        directory.path().join("conventions.toml"),
        "[commit]\nallow-empty-scope = true\n",
    )
    .unwrap();
    let accepted = run(directory.path(), &["-m", "feat(): x"], None).unwrap();
    assert_eq!(code(&accepted), 0, "{}", stderr(&accepted));

    let whitespace = run(directory.path(), &["-m", "feat(a b): x"], None).unwrap();
    assert_eq!(code(&whitespace), 1);
    assert!(
        stderr(&whitespace).contains("scope-whitespace"),
        "{}",
        stderr(&whitespace)
    );
}

#[test]
fn merge_and_fixup_messages_can_be_included() {
    let directory = worktree().unwrap();
    let ignored = run(directory.path(), &["-m", "fixup! feat: x"], None).unwrap();
    assert_eq!(code(&ignored), 0);

    fs::write(
        directory.path().join("conventions.toml"),
        "[commit]\nignore-fixup-squash = false\nignore-merge-commits = false\n",
    )
    .unwrap();
    let included = run(directory.path(), &["-m", "Merge branch 'main'"], None).unwrap();
    assert_eq!(code(&included), 1);
}

#[test]
fn explicit_config_outside_the_worktree_is_rejected() {
    let container = tempfile::tempdir().unwrap();
    let root = container.path().join("repo");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(
        container.path().join("outside.toml"),
        "[commit]\ntypes = [\"feat\"]\n",
    )
    .unwrap();
    let relative = Path::new("..").join("outside.toml");
    let output = run(
        &root,
        &["--config", relative.to_str().unwrap(), "-m", "feat: x"],
        None,
    )
    .unwrap();
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("outside the worktree"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn missing_explicit_config_is_rejected() {
    let directory = worktree().unwrap();
    let output = run(
        directory.path(),
        &["--config", "nope.toml", "-m", "feat: x"],
        None,
    )
    .unwrap();
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("does not exist"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn no_config_file_uses_defaults() {
    let directory = worktree().unwrap();
    let output = run(directory.path(), &["-m", "feat: x"], None).unwrap();
    assert_eq!(code(&output), 0);
}

#[test]
fn help_and_version_exit_zero() {
    let directory = worktree().unwrap();
    let help = run(directory.path(), &["--help"], None).unwrap();
    assert_eq!(code(&help), 0);
    assert!(stdout(&help).contains("Usage: fscommit"));

    let version = run(directory.path(), &["-V"], None).unwrap();
    assert_eq!(code(&version), 0);
    assert!(stdout(&version).contains(&format!("fscommit {}", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn package_paths_are_never_statted() {
    let directory = worktree().unwrap();
    fs::write(
        directory.path().join("conventions.toml"),
        "[[version.packages]]\nname = \"missing\"\npath = \"does/not/exist\"\n",
    )
    .unwrap();
    let output = run(directory.path(), &["-m", "feat: x"], None).unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

#[test]
fn shared_flags_are_accepted() {
    let directory = worktree().unwrap();
    let output = run(
        directory.path(),
        &["--quiet", "--verbose", "--color", "never", "-m", "feat: x"],
        None,
    )
    .unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

#[test]
fn an_invalid_color_exits_two() {
    let directory = worktree().unwrap();
    let output = run(
        directory.path(),
        &["--color", "rainbow", "-m", "feat: x"],
        None,
    )
    .unwrap();
    assert_eq!(code(&output), 2);
    assert!(
        stderr(&output).contains("auto, always, or never"),
        "{}",
        stderr(&output)
    );
}
