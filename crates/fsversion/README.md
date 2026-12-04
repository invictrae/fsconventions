# fsversion

Computes the next version from tags and commits, writes version files, updates the changelog, commits, and tags.

## Install

```sh
cargo install fsversion
```

## Usage

```sh
fsversion --init
fsversion --package api --changelog --commit --tag
fsversion --package api --dry-run --json
```

`--init` detects Cargo and npm packages and writes `conventions.toml`. A `feat` bumps minor, a `fix` bumps patch, and a breaking change bumps major (minor before 1.0). The worktree must be clean outside the files the run writes.

Configuration and the rest of the suite are documented in the [repository README](https://github.com/invictrae/fsconventions#readme).

## License

Apache-2.0
