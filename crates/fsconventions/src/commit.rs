//! Parses Conventional Commits headers, scopes, and breaking markers.

use std::fmt;
use std::ops::Range;

/// Why a header failed to match `<type>[(<scope>)][!]: <description>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeaderErrorKind {
    /// The header has no type.
    MissingType,
    /// The type contains whitespace or a closing parenthesis.
    InvalidType,
    /// A scope was opened but never closed.
    UnclosedScope,
    /// The scope contains whitespace.
    WhitespaceInScope,
    /// The scope contains a parenthesis.
    ParenthesisInScope,
    /// The header does not carry the required `: ` separator.
    MissingSeparator,
    /// The description is empty.
    EmptyDescription,
}

impl fmt::Display for HeaderErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingType => "expected a type before the scope or colon",
            Self::InvalidType => "type must not contain whitespace or `)`",
            Self::UnclosedScope => "scope is missing its closing `)`",
            Self::WhitespaceInScope => "scope must not contain whitespace",
            Self::ParenthesisInScope => "scope must not contain parentheses",
            Self::MissingSeparator => "expected `: ` after the header prefix",
            Self::EmptyDescription => "description must not be empty",
        })
    }
}

/// A header syntax error, with the byte offset of the offending character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderError {
    /// Byte offset in the header line.
    pub offset: usize,
    /// The kind of failure.
    pub kind: HeaderErrorKind,
}

impl fmt::Display for HeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}

impl std::error::Error for HeaderError {}

/// A parsed Conventional Commit message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMessage<'a> {
    /// The original type text.
    pub kind: &'a str,
    /// The scope text, including an empty scope when written as `()`.
    pub scope: Option<&'a str>,
    /// Byte offset of the first scope character in the header.
    pub scope_offset: Option<usize>,
    /// Whether `!` or an uppercase breaking footer marks a breaking change.
    pub breaking: bool,
    /// The description after `: `.
    pub description: &'a str,
    /// Line indices of the body, excluding the header and footer.
    pub body_lines: Range<usize>,
    /// Line indices of the footer section.
    pub footer_lines: Range<usize>,
}

/// Parses a commit message into its header, body and footer shape.
///
/// The scope is returned verbatim, including an empty scope: callers that
/// interpret scopes should treat an empty scope as absent.
///
/// # Errors
///
/// Returns a [`HeaderError`] when the first line does not match the grammar.
pub fn parse(message: &str) -> Result<CommitMessage<'_>, HeaderError> {
    let lines: Vec<&str> = message
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let header = lines.first().copied().unwrap_or("");
    let header = parse_header(header)?;

    let mut footer_start = None;
    let mut previous_blank = false;
    for (index, line) in lines.iter().enumerate().skip(1) {
        if footer_start.is_none() && previous_blank && footer_token(line).is_some() {
            footer_start = Some(index);
        }
        previous_blank = line.trim().is_empty();
    }

    let footer_start = footer_start.unwrap_or(lines.len());
    let footer = lines.get(footer_start..).unwrap_or(&[]);
    let breaking = header.marked
        || footer.iter().any(|line| {
            matches!(
                footer_token(line),
                Some("BREAKING CHANGE" | "BREAKING-CHANGE")
            )
        });

    Ok(CommitMessage {
        kind: header.kind,
        scope: header.scope,
        scope_offset: header.scope_offset,
        breaking,
        description: header.description,
        body_lines: 1..footer_start,
        footer_lines: footer_start..lines.len(),
    })
}

struct Header<'a> {
    kind: &'a str,
    scope: Option<&'a str>,
    scope_offset: Option<usize>,
    marked: bool,
    description: &'a str,
}

fn parse_header(header: &str) -> Result<Header<'_>, HeaderError> {
    let mut kind_end = 0;
    for (index, character) in header.char_indices() {
        if matches!(character, '(' | '!' | ':') {
            kind_end = index;
            break;
        }
        if character.is_whitespace() || character == ')' {
            return Err(HeaderError {
                offset: index,
                kind: HeaderErrorKind::InvalidType,
            });
        }
        kind_end = index.saturating_add(character.len_utf8());
    }
    let kind = header.get(..kind_end).unwrap_or_default();
    if kind.is_empty() {
        return Err(HeaderError {
            offset: 0,
            kind: HeaderErrorKind::MissingType,
        });
    }

    let mut cursor = kind_end;
    let mut scope = None;
    let mut scope_offset = None;
    if header
        .get(cursor..)
        .is_some_and(|rest| rest.starts_with('('))
    {
        let start = cursor.saturating_add(1);
        let mut close = None;
        for (offset, character) in header.get(start..).unwrap_or_default().char_indices() {
            let position = start.saturating_add(offset);
            if character == ')' {
                close = Some(position);
                break;
            }
            if character.is_whitespace() {
                return Err(HeaderError {
                    offset: position,
                    kind: HeaderErrorKind::WhitespaceInScope,
                });
            }
            if character == '(' {
                return Err(HeaderError {
                    offset: position,
                    kind: HeaderErrorKind::ParenthesisInScope,
                });
            }
        }
        let close = close.ok_or(HeaderError {
            offset: cursor,
            kind: HeaderErrorKind::UnclosedScope,
        })?;
        scope = header.get(start..close);
        scope_offset = Some(start);
        cursor = close.saturating_add(1);
    }

    let marked = header
        .get(cursor..)
        .is_some_and(|rest| rest.starts_with('!'));
    if marked {
        cursor = cursor.saturating_add(1);
    }

    let rest = header.get(cursor..).unwrap_or_default();
    let Some(after) = rest.strip_prefix(": ") else {
        return Err(HeaderError {
            offset: cursor,
            kind: HeaderErrorKind::MissingSeparator,
        });
    };
    if after.is_empty() {
        return Err(HeaderError {
            offset: cursor.saturating_add(2),
            kind: HeaderErrorKind::EmptyDescription,
        });
    }

    Ok(Header {
        kind,
        scope,
        scope_offset,
        marked,
        description: after,
    })
}

fn footer_token(line: &str) -> Option<&str> {
    for token in ["BREAKING CHANGE", "BREAKING-CHANGE"] {
        if let Some(rest) = line.strip_prefix(token)
            && (rest.starts_with(": ") || rest.starts_with(" #"))
        {
            return Some(token);
        }
    }
    let end = line.char_indices().find_map(|(index, character)| {
        (!(character.is_ascii_alphanumeric() || character == '_' || character == '-'))
            .then_some(index)
    })?;
    if end == 0 {
        return None;
    }
    let rest = line.get(end..)?;
    if rest.starts_with(": ") || rest.starts_with(" #") {
        line.get(..end)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(message: &str) -> Result<CommitMessage<'_>, HeaderError> {
        parse(message)
    }

    #[test]
    fn parses_type_scope_and_description() {
        let parsed = header("feat(parser): add support\n").unwrap();
        assert_eq!(parsed.kind, "feat");
        assert_eq!(parsed.scope, Some("parser"));
        assert_eq!(parsed.description, "add support");
        assert!(!parsed.breaking);
    }

    #[test]
    fn parses_no_scope_and_bang() {
        let parsed = header("feat!: break").unwrap();
        assert_eq!(parsed.scope, None);
        assert!(parsed.breaking);
        assert_eq!(parsed.description, "break");
    }

    #[test]
    fn accepts_an_empty_scope_and_keeps_it_visible() {
        let parsed = header("feat(): x").unwrap();
        assert_eq!(parsed.scope, Some(""));
    }

    #[test]
    fn rejects_scope_whitespace_everywhere() {
        let error = header("feat(a b): x").unwrap_err();
        assert_eq!(error.kind, HeaderErrorKind::WhitespaceInScope);
    }

    #[test]
    fn rejects_missing_colon_space() {
        assert_eq!(
            header("feat:x").unwrap_err().kind,
            HeaderErrorKind::MissingSeparator
        );
        assert_eq!(
            header("feat: ").unwrap_err().kind,
            HeaderErrorKind::EmptyDescription
        );
    }

    #[test]
    fn breaking_footer_requires_uppercase_token() {
        assert!(header("feat: x\n\nBREAKING CHANGE: y").unwrap().breaking);
        assert!(header("feat: x\n\nBREAKING-CHANGE: y").unwrap().breaking);
        assert!(!header("feat: x\n\nbreaking change: y").unwrap().breaking);
        assert!(!header("feat: x\n\nBreaking Change: y").unwrap().breaking);
        assert!(!header("feat: x\n\nBREAKING CHANGE y").unwrap().breaking);
    }

    #[test]
    fn classifies_body_and_footer_lines() {
        let parsed = header("feat: x\n\nbody\n\nRefs: #1\nCloses: #2\n").unwrap();
        assert_eq!(parsed.body_lines, 1..4);
        assert_eq!(parsed.footer_lines, 4..7);
    }
}
