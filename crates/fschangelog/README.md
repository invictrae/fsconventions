# fschangelog

Prints one changelog section from git history.

## Install

```sh
cargo install fschangelog
```

## Usage

```sh
fschangelog --package api --version 1.2.0 -o crates/api/CHANGELOG.md
```

Without `--version`, it renders unreleased commits. A section collects commits that change a file under the package directory. Pass `--package` when several packages are declared in `conventions.toml`.

Configuration is documented in the [repository README](https://github.com/invictrae/fsconventions#readme).

## License

Apache-2.0
