# fsconventions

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

## Releasing a package

`fsversion` computes one package's next version from its tags and commits, then writes it.

```sh
fsversion --package api                  # write version files
fsversion --package api --changelog      # also insert the changelog section
fsversion --package api --commit         # also commit the release-owned files
fsversion --package api --commit --tag   # also create the annotated tag
fsversion --package api --dry-run --json # check only
```

It prints `api 1.2.3 -> 1.3.0 (minor)`, `api -> 0.1.0 (minor)` on a first release, or `api: nothing to release`. `--json` prints one object with the plan, `steps`, and `dependents`; `--dry-run` writes nothing.

fsversion writes the next version to the manifest and every `[[version.packages.files]]` target. A target is a TOML key, a JSON key, or a regex with one capture group. It trusts the manifest version; if there is no manifest, it trusts the first target. Every target must already hold the tag version or the next one. It also rewrites this package's entry in Cargo.lock and its npm lockfiles, without touching dependency versions. `write-version = false` skips these writes.

`--commit` puts the files this run changed into one commit, `chore(release): api 1.2.3 -> 1.3.0`. A first release commits as `api 0.1.0`. The commit takes its author, committer, and signature from your git config, and runs no hooks.

Everything outside the release files must be clean. The release files are the targets, the lockfiles, and the changelog. fsversion reports a changed release file and commits it when this run stages it. A moved `HEAD` or an existing tag stops the run before it writes anything.

`--tag` creates an annotated tag named by the template with the message `api 1.3.0`, and signs it when `tag.gpgSign` is set. `--tag` requires `--commit`. When a run fails, run the same command again. It skips the commit that exists and finishes the remaining steps.

The current version is the greatest reachable tag matching `[version].tag-template`. A `feat` bumps minor, `fix` patch, and a breaking change major (minor on `0.y.z`); everything else bumps nothing, and reverts cancel their targets.

```toml
[version]
tag-template = "{package}-v{version}"
first-version = "0.1.0"
breaking-pre-1 = "minor"   # or "major": 1.0.0 for a 0.x break

[version.type-bumps]
security = "patch"         # minor, patch, or none; breaking still wins
```

Not a repository, a detached `HEAD`, an unfinished merge/rebase/cherry-pick/revert, or an unparsable or duplicated tag exits 1.

## Linting commit messages

Pass the message with `-m MESSAGE`, from a file with `--edit FILE`, or on stdin. If there is no message and stdin is a terminal, it exits 2.

```sh
fscommit --edit "$1"
```

A clean message prints nothing and exits 0. Problems print one line each and exit 1. `--edit` drops comment lines and everything after the scissors line. Other failures exit 2 for a bad command or config, or 3 when a file cannot be read.

## License

Apache-2.0.
