# fsversion

[![crates.io](https://img.shields.io/crates/v/fsversion.svg)](https://crates.io/crates/fsversion) [![docs.rs](https://img.shields.io/docsrs/fsversion.svg)](https://docs.rs/fsversion) [![license](https://img.shields.io/crates/l/fsversion.svg)](https://crates.io/crates/fsversion)

Computes the next [SemVer](https://semver.org/) version from tags and commits, writes version files, updates the changelog, commits, and tags.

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

`--init` writes all three sections of `conventions.toml` (`[commit]`, the changelog sections, and `[version]`), detecting Cargo and npm packages to fill in version targets; if no package is detected and no ecosystem is entered, it writes nothing. The other tools' profiles are narrower: `fscommit --init` writes `[commit]`, and `fschangelog --init` writes the changelog sections and `[version]`. `--with commit`, `--with changelog`, and `--with version` add sections, so any tool can prepare the file for the others; `--with all` writes every section. An existing file is merged section by section: a matching section is left untouched, and a differing one is refused unless `--force`, which replaces only the differing sections. `--init --dry-run` prints the merged document without writing it.

Init lives in the shared `fsconventions` library: library consumers call `fsconventions::init` directly, and the `fsversion` init module is gone.

A `feat` bumps minor, a `fix` bumps patch, and a breaking change bumps major (minor before 1.0). The worktree must be clean outside the files the run writes.

Configuration and the rest of the suite are documented in the [repository README](https://github.com/invictrae/fsconventions#readme).

## License

Apache-2.0
