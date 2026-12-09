## [0.2.0](https://github.com/invictrae/fsconventions/compare/fschangelog-v0.1.1...fschangelog-v0.2.0) - 2026-12-09

### Added

- **init:** add init to fschangelog ([`cb87527`](https://github.com/invictrae/fsconventions/commit/cb875277643ca489dd1bb536c12222e560483d2f))

### Changed

- replace the quiet flag with diagnostics levels ([`81b4bf9`](https://github.com/invictrae/fsconventions/commit/81b4bf9352d86016615e3eac7ad5a9cbcfa0aa79))
- **fschangelog:** fall back to the shared changelog sections ([`8edd64f`](https://github.com/invictrae/fsconventions/commit/8edd64f8272124daa67f36b91eaf399b42ce5b16))

## [0.1.1](https://github.com/invictrae/fsconventions/compare/fschangelog-v0.1.0...fschangelog-v0.1.1) - 2026-12-04

### Fixed

- add crate readmes and crates.io keywords ([`ed36724`](https://github.com/invictrae/fsconventions/commit/ed36724e10e41ebd0191fa9c0f2f29e45e02213e))

## [0.1.0] - 2026-12-04

### Added

- load and validate package dependents sections ([`016ece6`](https://github.com/invictrae/fsconventions/commit/016ece6122475c211a6018c6cefe4901eec906c6))
- **config:** add lockfile rules and quoted key segments ([`eb541c5`](https://github.com/invictrae/fsconventions/commit/eb541c5c0b5d31db3a906b6de9ddb9179d977a88))
- create the release commit and annotated tag ([`e869b76`](https://github.com/invictrae/fsconventions/commit/e869b7645b5a31546dbc5b0eac5a47c090fc7d8c))
- validate version targets and render planned release sections ([`00da958`](https://github.com/invictrae/fsconventions/commit/00da958e7e1b30ee3d083d991ef6055e4d35bedf))
- read release state and shared tag versions ([`cedc044`](https://github.com/invictrae/fsconventions/commit/cedc04493321d173d4b783115efac49b230dfbc2))
- attribute changelog commits to the declared package path ([`5d74dcc`](https://github.com/invictrae/fsconventions/commit/5d74dccd82c64707a68b192526c94af00e790329))
- reject escaping paths for every package file ([`7904bb1`](https://github.com/invictrae/fsconventions/commit/7904bb107b8ab9bdb70424886b95287be1d9d019))
- add the changelog command ([`85e5f0f`](https://github.com/invictrae/fsconventions/commit/85e5f0f87430beac7f47dd17be5effd128d389f8))
- choose the releases to compare ([`59b7145`](https://github.com/invictrae/fsconventions/commit/59b71450a6fa34b2e90621bf1d66abde5db17678))
- group commits into changelog sections ([`9c93170`](https://github.com/invictrae/fsconventions/commit/9c93170afef0e5931e1fe925953bc9cd9ebfa29c))
- read tags and commits from the repository ([`4303127`](https://github.com/invictrae/fsconventions/commit/43031278696cd9fdc45365ecab9650fd0a7d42c2))

### Changed

- **BREAKING** **config:** drop package manifest field and enum ([`2c3eb16`](https://github.com/invictrae/fsconventions/commit/2c3eb167843e0ef137d2e9c27048da6ecb3199e0))

### Fixed

- avoid an unused mut on unix symlink reads ([`efe9955`](https://github.com/invictrae/fsconventions/commit/efe99552acd6761a81b4d1b3639c2ba1f1d487c8))
- preserve comments and resume partial version writes ([`b43a75a`](https://github.com/invictrae/fsconventions/commit/b43a75adbbed20e40fd58b630899a580e4781c2b))
- treat a CRLF checkout as clean ([`a786f2c`](https://github.com/invictrae/fsconventions/commit/a786f2c58acf544bf2568c02a22832bc55b3ecf8))
- skip ignored files when checking the worktree ([`9ea2696`](https://github.com/invictrae/fsconventions/commit/9ea26962b21ec99584962175198cc4f4d40c3fbf))

