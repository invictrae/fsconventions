# fsconventions

Shared library for the fsconventions suite. It parses Conventional Commit messages, reads the `conventions.toml` schema, classifies version bumps, and plans releases.

The command line tools built on it are [fscommit](https://crates.io/crates/fscommit), [fschangelog](https://crates.io/crates/fschangelog), and [fsversion](https://crates.io/crates/fsversion). The suite is documented in the [repository README](https://github.com/invictrae/fsconventions#readme).

## Install

```toml
[dependencies]
fsconventions = "0.1"
```

Requires Rust 1.88 or newer.

## License

Apache-2.0
