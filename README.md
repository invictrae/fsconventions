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

The `[[changelog.sections]]` entries replace the default sections, which are Added, Changed, Deprecated, Removed, Fixed, and Security. Sections render in the order you declare them. A type belongs to one section and must also appear in `[commit].types`.

```toml
[[changelog.sections]]
title = "Added"
types = ["feat"]

[[changelog.sections]]
title = "Fixed"
types = ["fix"]
```

Each `[[version.packages]]` entry declares a name, a directory relative to the repository root, and optionally its own manifest and changelog. Names and directories must be unique, and no directory may sit inside another. The directory must exist. A missing directory, a path that points outside the repository, or a repeated name or path stops the tool, and the error names the path that is wrong.

```toml
[[version.packages]]
name = "api"
path = "crates/api"
changelog = "crates/api/CHANGELOG.md"
```

With no packages declared there is one package at the repository root.

The nearest `conventions.toml` between the current directory and the repository root is used. `--config PATH` uses that file instead, and the file must be inside the repository.

## Rendering changelogs

`fschangelog` prints one Markdown section. By default that section holds the unreleased commits. Pass `--version` to render the release with that version instead.

```sh
fschangelog --package api --version 1.2.0 -o crates/api/CHANGELOG.md
```

A commit belongs to a package when it changes a file below that package's declared directory. Render each package into its own changelog file. Nothing is written at the repository root. Once several packages are declared you must pass `--package`, and an unknown name exits 2.

## Planning a release

`fsversion` prints the next version of one package from its reachable tags and the commits since the last one. It writes nothing.

```sh
fsversion --package api
fsversion --package api --dry-run --json
```

The plan line reads `api 1.2.3 -> 1.3.0 (minor)`, or `api -> 0.1.0 (minor)` on a first release, or `api: nothing to release` when no commit changes the version. `--dry-run` adds the `dry-run: ` prefix. `--json` prints one object with the package, current and next versions, bump, tag, commit count, dry-run and clean flags, steps, and dependents.

The greatest reachable tag naming `[version].tag-template` is the current version. Its `{version}` capture must be a semantic version, two reachable tags may not share a precedence, and a match without a parseable capture stops the run.

```toml
[version]
tag-template = "{package}-v{version}"
first-version = "0.1.0"
breaking-pre-1 = "minor"   # or "major", which gives 1.0.0 for a 0.x break

[version.type-bumps]
security = "patch"         # minor, patch, or none; a breaking marker still wins
```

A package without a tag releases `first-version` exactly. A `feat` bumps the minor, a `fix` the patch, anything else nothing, and a breaking change the major, or the minor when the base is `0.y.z`. Reverts cancel the commits they name, and two reverts of the same commit restore it.

Not a repository, a bare repository, a detached `HEAD`, an unfinished merge, rebase, cherry-pick, or revert, and an unparsable or duplicated tag exit 1.

## Linting commit messages

Pass the message with `-m MESSAGE`, from a file with `--edit FILE`, or on stdin. If there is no message and stdin is a terminal, it exits 2.

```sh
fscommit --edit "$1"
```

A clean message prints nothing and exits 0. Problems print one line each and exit 1. `--edit` drops comment lines and everything after the scissors line. Other failures exit 2 for a bad command or config, or 3 when a file cannot be read.

## License

Apache-2.0.
