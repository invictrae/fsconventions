# fscommit

A modular suite of Rust tools for Conventional Commits.

- `fscommit` checks commit messages.
- `fschangelog` writes changelog sections from git history.
- `fsversion` computes the next version and releases one package.

## Configuration

All three tools read one optional `conventions.toml`. A misspelled section or key stops the tool with an error.

The `[commit]` section:

```toml
[commit]
types = ["build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test"]
scopes = []                # empty accepts any non-empty scope
header-length = 100
body-line-length = 100
footer-line-length = 100
allow-empty-scope = false
ignore-merge-commits = true
ignore-fixup-squash = true
```

The nearest `conventions.toml` between the current directory and the repository root is used. `--config PATH` uses that file instead, and the file must be inside the repository.

## Linting commit messages

Pass the message with `-m MESSAGE`, from a file with `--edit FILE`, or on stdin. If there is no message and stdin is a terminal, it exits 2.

```sh
fscommit --edit "$1"
```

A clean message prints nothing and exits 0. Problems print one line each and exit 1. `--edit` drops comment lines and everything after the scissors line. Other failures exit 2 for a bad command or config, or 3 when a file cannot be read.

## License

Apache-2.0.
