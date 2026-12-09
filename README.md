# fsconventions

[![CI](https://img.shields.io/github/actions/workflow/status/invictrae/fsconventions/ci.yml?branch=main)](https://github.com/invictrae/fsconventions/actions/workflows/ci.yml) [![license](https://img.shields.io/crates/l/fsconventions.svg)](https://crates.io/crates/fsconventions)

A modular suite of Rust tools for software conventions.

- `fscommit` checks commit messages against [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/).
- `fschangelog` writes [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) sections from git history.
- `fsversion` computes the next [SemVer](https://semver.org/) version and releases one package.

## Getting started

Every tool can generate `conventions.toml` with `--init`, writing the sections it reads by default:

- `fscommit --init` writes `[commit]`.
- `fschangelog --init` writes the changelog sections and `[version]`.
- `fsversion --init` writes all three.

`--with commit`, `--with changelog`, and `--with version` add sections, so any tool can prepare the file for the others; `--with all` writes every section. An existing file is merged section by section: a matching section is left untouched, and a differing one is refused unless `--force`, which replaces only the differing sections. `--init --dry-run` prints the merged document without writing it. When the version section is selected, init detects Cargo and npm packages and fills in version targets, plus lockfile rules and dependents sections when it finds them; if no package is detected and no ecosystem is entered, it writes nothing.

```sh
fsversion --init
fsversion --package api --dry-run
fsversion --package api --changelog --commit --tag
```

If detection misses your layout, declare the package and target by hand using the examples below.

`fsversion` reads the nearest `conventions.toml` from the current directory up to the repository root. `--config PATH` uses a specific file.

## Configuration

All three tools read one optional `conventions.toml`.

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

The worktree must be clean outside the files this run writes. `--tag` requires `--commit`.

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

## License

Apache-2.0.
