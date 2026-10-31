# fscommit

A modular suite of Rust tools for Conventional Commits.

- `fscommit`: lints commit messages against Conventional Commits.
- `fschangelog`: renders changelog sections from git history.
- `fsversion`: computes the next version and releases one package: versions, changelog, commit, tag.

## Configuration

All three binaries read the same optional `conventions.toml`, with `[commit]`, `[changelog]`, and `[version]` sections. Defaults let a single-package repository run without a config file. Unknown sections and keys are errors, not warnings.

## License

Apache-2.0.
