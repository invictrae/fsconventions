//! The commit-message lint rules.

use fsconventions::commit::HeaderErrorKind;
use fsconventions::{CommitConfig, CommitMessage, Diagnostic, parse};

/// The violations found in one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report<'a> {
    /// Every violation, in source order.
    pub diagnostics: Vec<Diagnostic<'a>>,
}

impl Report<'_> {
    /// Returns true when the message passed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// Lints one commit message against the commit configuration.
///
/// Merge commits and `fixup!`, `squash!` and `amend!` messages are skipped
/// when the matching config flag is on.
#[must_use]
pub fn lint<'a>(config: &CommitConfig, label: &'a str, message: &str) -> Report<'a> {
    let mut diagnostics = Vec::new();
    if is_ignored(config, message) {
        return Report { diagnostics };
    }

    let parsed = match parse(message) {
        Ok(parsed) => parsed,
        Err(error) => {
            let rule = if error.kind == HeaderErrorKind::WhitespaceInScope {
                "scope-whitespace"
            } else {
                "header-format"
            };
            diagnostics.push(Diagnostic::new(
                label,
                1,
                error.offset.saturating_add(1),
                rule,
                error.kind.to_string(),
            ));
            return Report { diagnostics };
        }
    };

    check_header(config, label, message, &parsed, &mut diagnostics);
    check_lines(config, label, message, &parsed, &mut diagnostics);
    Report { diagnostics }
}

fn check_header<'a>(
    config: &CommitConfig,
    label: &'a str,
    message: &str,
    parsed: &CommitMessage<'_>,
    diagnostics: &mut Vec<Diagnostic<'a>>,
) {
    let first_line = message.split('\n').next().unwrap_or_default();
    let header = first_line.strip_suffix('\r').unwrap_or(first_line);
    if header.len() > config.header_length {
        diagnostics.push(Diagnostic::new(
            label,
            1,
            config.header_length.saturating_add(1),
            "header-length",
            format!(
                "header is {} bytes, the limit is {}",
                header.len(),
                config.header_length
            ),
        ));
    }
    if parsed.kind.chars().any(char::is_uppercase) {
        diagnostics.push(Diagnostic::new(
            label,
            1,
            1,
            "type-case",
            format!("type `{}` must be lowercase", parsed.kind),
        ));
    }
    if !config.types.iter().any(|kind| kind == parsed.kind) {
        diagnostics.push(Diagnostic::new(
            label,
            1,
            1,
            "type-enum",
            format!("type `{}` is not one of the accepted types", parsed.kind),
        ));
    }
    check_scope(config, label, parsed, diagnostics);
}

fn check_scope<'a>(
    config: &CommitConfig,
    label: &'a str,
    parsed: &CommitMessage<'_>,
    diagnostics: &mut Vec<Diagnostic<'a>>,
) {
    let Some(scope) = parsed.scope else {
        return;
    };
    let column = parsed.scope_offset.unwrap_or_default().saturating_add(1);
    if scope.is_empty() {
        if !config.allow_empty_scope {
            diagnostics.push(Diagnostic::new(
                label,
                1,
                column,
                "scope-empty",
                "scope must not be empty",
            ));
        }
    } else if !config.scopes.is_empty() && !config.scopes.iter().any(|allowed| allowed == scope) {
        diagnostics.push(Diagnostic::new(
            label,
            1,
            column,
            "scope-enum",
            format!("scope `{scope}` is not one of the accepted scopes"),
        ));
    }
}

fn check_lines<'a>(
    config: &CommitConfig,
    label: &'a str,
    message: &str,
    parsed: &CommitMessage<'_>,
    diagnostics: &mut Vec<Diagnostic<'a>>,
) {
    let lines: Vec<&str> = message
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    for index in parsed.body_lines.clone() {
        check_line(
            diagnostics,
            label,
            &lines,
            index,
            config.body_line_length,
            "body-line-length",
        );
    }
    for index in parsed.footer_lines.clone() {
        check_line(
            diagnostics,
            label,
            &lines,
            index,
            config.footer_line_length,
            "footer-line-length",
        );
    }
}

fn check_line<'a>(
    diagnostics: &mut Vec<Diagnostic<'a>>,
    label: &'a str,
    lines: &[&str],
    index: usize,
    limit: usize,
    rule: &'static str,
) {
    let Some(line) = lines.get(index) else {
        return;
    };
    if line.len() > limit {
        diagnostics.push(Diagnostic::new(
            label,
            index.saturating_add(1),
            limit.saturating_add(1),
            rule,
            format!("line is {} bytes, the limit is {limit}", line.len()),
        ));
    }
}

fn is_ignored(config: &CommitConfig, message: &str) -> bool {
    let first = message.split('\n').next().unwrap_or_default();
    let first = first.strip_suffix('\r').unwrap_or(first);
    (config.ignore_merge_commits && first.starts_with("Merge "))
        || (config.ignore_fixup_squash
            && ["fixup!", "squash!", "amend!"]
                .iter()
                .any(|prefix| first.starts_with(prefix)))
}
