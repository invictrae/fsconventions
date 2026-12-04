# fsconventions

[![CI](https://img.shields.io/github/actions/workflow/status/invictrae/fsconventions/ci.yml?branch=main)](https://github.com/invictrae/fsconventions/actions/workflows/ci.yml) [![license](https://img.shields.io/crates/l/fsconventions.svg)](https://crates.io/crates/fsconventions) [![stars](https://img.shields.io/github/stars/invictrae/fsconventions.svg)](https://github.com/invictrae/fsconventions/stargazers) [![issues](https://img.shields.io/github/issues/invictrae/fsconventions.svg)](https://github.com/invictrae/fsconventions/issues) [![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-%23FE5196?logo=conventionalcommits&logoColor=white)](https://conventionalcommits.org)

A modular suite of Rust tools for Conventional Commits.

- `fscommit` checks commit messages.
- `fschangelog` writes changelog sections from git history.
- `fsversion` computes the next version and releases one package.

## Getting started

Run `fsversion --init` once. It detects Cargo and npm packages and writes a `conventions.toml` with version targets, plus lockfile rules and dependents sections when it finds them.

```sh
fsversion --init
fsversion --package api --dry-run
fsversion --package api --changelog --commit --tag
```

`--init --dry-run` prints the file without writing it. `--init --force` replaces an existing file. If detection misses your layout, declare the package and target by hand using the examples below.

`fsversion` reads the nearest `conventions.toml` from the current directory up to the repository root. `--config PATH` uses a specific file.

## Configuration

All three tools read one optional `conventions.toml`. A misspelled section or key stops the tool with an error.

The `[commit]` section:

```toml
[commit]
types = ["build", "chore", "docs", "feat", "fix", "ops", "perf", "refactor", "revert", "style", "test"]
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

## Packages

A package is one versioned unit. Declare it with a name and a directory relative to the repository root, then add a version target:

```toml
[[version.packages]]
name = "api"
path = "crates/api"

[[version.packages.files]]
path = "crates/api/Cargo.toml"
format = "toml"
key = "package.version"
```

Names and paths must be unique, and one package directory cannot sit inside another. The directory must exist. With no packages declared, the repository root is one package. The changelog defaults to `<path>/CHANGELOG.md`. A package can release from tags alone and skip the target.

`format` is `toml`, `json`, or `regex`. Use `key` for TOML and JSON, or `regex` with one capture group. The file must stay inside the package directory. In a key, `*` matches one entry.

### Lockfiles

A lockfile rule writes this package's version into one entry of a shared lockfile:

```toml
[[version.packages.lockfiles]]
path = "Cargo.lock"
format = "toml"
key = "package.*.version"
where = { name = "{package}" }
absent = ["source"]
```

`where` selects the entry, `absent` skips entries with those fields, and `{package}` is replaced by the package name. The rule must match exactly one entry.

### Dependents

A dependents section makes `fsversion` report other packages whose requirement the next version would break. It never edits them.

```toml
[version.packages.dependents]
manifest = "crates/api/Cargo.toml"
name-key = "package.name"
tables = ["dependencies"]
requirement = "cargo"
```

`tables` lists the dependency tables to scan. `requirement` is `cargo` or `npm`.

## Releasing

`fsversion` computes the next version from tags and commits, then writes it.

```sh
fsversion --package api                  # write version files
fsversion --package api --changelog      # also update the changelog
fsversion --package api --commit         # also commit
fsversion --package api --commit --tag   # also tag
fsversion --package api --dry-run --json # preview
```

Pass `--package` when more than one package is declared. It prints `api 1.2.3 -> 1.3.0 (minor)`, `api -> 0.1.0 (minor)` on a first release, or `api: nothing to release`.

A `feat` bumps minor, `fix` patch, and a breaking change major (minor before 1.0). Reverts cancel their target. The tag template and first version live in `[version]`:

```toml
[version]
tag-template = "{package}-v{version}"
first-version = "0.1.0"
```

The worktree must be clean outside the files this run writes. `--tag` requires `--commit`. If a run fails, run it again; completed steps are skipped.

## Changelogs

`fschangelog` prints one release section from git history:

```sh
fschangelog --package api --version 1.2.0 -o crates/api/CHANGELOG.md
```

Without `--version` it renders unreleased commits. The section collects commits that change a file under the package directory. Pass `--package` when several packages are declared.

## Commit messages

`fscommit` checks a message from `-m`, `--edit FILE`, or stdin:

```sh
fscommit --edit "$1"
```

A clean message prints nothing and exits 0. Problems print one line each and exit 1. Bad arguments or config exit 2; unreadable files exit 3.

## License

Apache-2.0.
