# fscommit

[![crates.io](https://img.shields.io/crates/v/fscommit.svg)](https://crates.io/crates/fscommit) [![downloads](https://img.shields.io/crates/d/fscommit.svg)](https://crates.io/crates/fscommit) [![msrv](https://img.shields.io/crates/msrv/fscommit.svg)](https://crates.io/crates/fscommit) [![docs.rs](https://img.shields.io/docsrs/fscommit.svg)](https://docs.rs/fscommit) [![license](https://img.shields.io/crates/l/fscommit.svg)](https://crates.io/crates/fscommit)

Checks a commit message against Conventional Commits and the repository's `conventions.toml`.

## Install

```sh
cargo install fscommit
```

## Usage

```sh
fscommit --edit .git/COMMIT_EDITMSG
fscommit -m "feat(api): add pagination"
```

Use it as a `commit-msg` hook:

```sh
#!/bin/sh
exec fscommit --edit "$1"
```

A clean message prints nothing and exits 0. Every violation prints one line and the command exits 1.

Configuration and the rest of the suite are documented in the [repository README](https://github.com/invictrae/fsconventions#readme).

## License

Apache-2.0
