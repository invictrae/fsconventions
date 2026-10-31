use fscommit::lint;
use fsconventions::CommitConfig;

fn rules(config: &CommitConfig, message: &str) -> Vec<&'static str> {
    lint(config, "<message>", message)
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.rule)
        .collect()
}

const fn empty() -> Vec<&'static str> {
    Vec::new()
}

#[test]
fn passing_message_has_no_violations() {
    let report = lint(
        &CommitConfig::default(),
        "<message>",
        "feat(parser): add support",
    );
    assert!(report.is_empty(), "{:?}", report.diagnostics);
}

#[test]
fn every_violation_is_reported() {
    let config = CommitConfig {
        header_length: 10,
        ..CommitConfig::default()
    };
    let report = lint(&config, "<message>", "wip: add a very long description");
    assert_eq!(
        report
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.rule)
            .collect::<Vec<_>>(),
        ["header-length", "type-enum"]
    );
}

#[test]
fn body_and_footer_lines_have_separate_limits() {
    let config = CommitConfig {
        body_line_length: 5,
        footer_line_length: 5,
        ..CommitConfig::default()
    };
    let report = lint(&config, "<message>", "feat: x\n\nlongbody\n\nRefs: #123");
    assert_eq!(
        report
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.rule, diagnostic.line))
            .collect::<Vec<_>>(),
        [("body-line-length", 3), ("footer-line-length", 5)]
    );
}

#[test]
fn empty_scope_needs_the_config_flag() {
    assert_eq!(
        rules(&CommitConfig::default(), "feat(): x"),
        ["scope-empty"]
    );
    let config = CommitConfig {
        allow_empty_scope: true,
        ..CommitConfig::default()
    };
    assert_eq!(rules(&config, "feat(): x"), empty());
}

#[test]
fn whitespace_in_a_scope_is_always_rejected() {
    let config = CommitConfig {
        allow_empty_scope: true,
        ..CommitConfig::default()
    };
    assert_eq!(rules(&config, "feat(a b): x"), ["scope-whitespace"]);
}

#[test]
fn configured_scopes_are_an_allowlist() {
    let config = CommitConfig {
        scopes: vec!["api".to_owned()],
        ..CommitConfig::default()
    };
    assert_eq!(rules(&config, "feat(api): x"), empty());
    assert_eq!(rules(&config, "feat(web): x"), ["scope-enum"]);
}

#[test]
fn configured_types_narrow_and_widen_the_list() {
    assert_eq!(rules(&CommitConfig::default(), "wip: x"), ["type-enum"]);
    let widened = CommitConfig {
        types: vec!["wip".to_owned()],
        ..CommitConfig::default()
    };
    assert_eq!(rules(&widened, "wip: x"), empty());
    let narrowed = CommitConfig {
        types: vec!["feat".to_owned()],
        ..CommitConfig::default()
    };
    assert_eq!(rules(&narrowed, "fix: x"), ["type-enum"]);
}

#[test]
fn uppercase_types_are_reported() {
    assert_eq!(
        rules(&CommitConfig::default(), "Feat: x"),
        ["type-case", "type-enum"]
    );
}

#[test]
fn merge_and_fixup_messages_are_ignored_by_default() {
    let config = CommitConfig::default();
    assert_eq!(rules(&config, "Merge branch 'main' into feature"), empty());
    assert_eq!(rules(&config, "fixup! feat: x"), empty());
    assert_eq!(rules(&config, "squash! feat: x"), empty());
    assert_eq!(rules(&config, "amend! feat: x"), empty());
}

#[test]
fn ignore_flags_can_include_those_messages() {
    let config = CommitConfig {
        ignore_merge_commits: false,
        ignore_fixup_squash: false,
        ..CommitConfig::default()
    };
    assert_eq!(rules(&config, "Merge branch 'main'"), ["header-format"]);
    assert_eq!(rules(&config, "fixup! feat: x"), ["header-format"]);
}

#[test]
fn breaking_markers_do_not_change_the_verdict() {
    let config = CommitConfig::default();
    assert_eq!(rules(&config, "feat!: x"), empty());
    assert_eq!(rules(&config, "feat: x\n\nBREAKING CHANGE: y"), empty());
    assert_eq!(rules(&config, "feat: x\n\nBREAKING-CHANGE: y"), empty());
}

#[test]
fn crlf_messages_are_linted_like_lf_messages() {
    let config = CommitConfig::default();
    assert_eq!(rules(&config, "feat: x\r\n\r\nbody\r\n"), empty());
}
