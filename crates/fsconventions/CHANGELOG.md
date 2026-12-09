## [0.2.0](https://github.com/invictrae/fsconventions/compare/fsconventions-v0.1.1...fsconventions-v0.2.0) - 2026-12-09

### Added

- **init:** merge selected sections into an existing config ([`317a174`](https://github.com/invictrae/fsconventions/commit/317a174b58d0572510fefd12e921596c5e8645d1))
- **init:** compare an existing config before writing ([`c8659fa`](https://github.com/invictrae/fsconventions/commit/c8659fa087a7dbe2ecf53e128ddc8715bca71bf8))
- **init:** render sections and compose the fresh config ([`d7f1e87`](https://github.com/invictrae/fsconventions/commit/d7f1e87b93e6abe25c96c5f91282f63530fa61c8))
- export the shared changelog defaults ([`7b14ae2`](https://github.com/invictrae/fsconventions/commit/7b14ae2439743cd19d17f312aaa042efdc1a73c4))
- define the default changelog sections once ([`c713a3e`](https://github.com/invictrae/fsconventions/commit/c713a3e284942618446df9dd206f9a35097053d2))

### Changed

- export only the shared section defaults ([`cd0290e`](https://github.com/invictrae/fsconventions/commit/cd0290e9d34fa097772ba355e7ac4c0b1a19ebce))
- build the shared init scan result in one expression ([`6531e90`](https://github.com/invictrae/fsconventions/commit/6531e90ffd260b7878cee9557022274e44b4fe10))
- move the config generator into the shared library ([`22cc475`](https://github.com/invictrae/fsconventions/commit/22cc4753741669ddd5b2a3ded5c751bfd1f59238))

### Fixed

- **init:** reject an unreadable existing config ([`37cf9f5`](https://github.com/invictrae/fsconventions/commit/37cf9f5084711b44c295368362355b32da0c077e))
- **init:** keep an empty section selection header-only ([`c3df565`](https://github.com/invictrae/fsconventions/commit/c3df565c5f94e2c0857b3a3b4eb4301b50946203))

## [0.1.1](https://github.com/invictrae/fsconventions/compare/fsconventions-v0.1.0...fsconventions-v0.1.1) - 2026-12-04

### Fixed

- add crate readmes and crates.io keywords ([`ed36724`](https://github.com/invictrae/fsconventions/commit/ed36724e10e41ebd0191fa9c0f2f29e45e02213e))

## [0.1.0] - 2026-12-04

### Added

- replace ci with ops in default types ([`5b0af87`](https://github.com/invictrae/fsconventions/commit/5b0af87f06d29776e333c629ec0f038f9ada6a34))
- **fsversion:** add init for cargo repositories ([`4e34e9e`](https://github.com/invictrae/fsconventions/commit/4e34e9e4848606a7356efd9ac04e643d571da14a))
- build version targets from declared package files ([`387775b`](https://github.com/invictrae/fsconventions/commit/387775badf0c48262fe4057a2ce402cb552901af))
- load and validate package dependents sections ([`016ece6`](https://github.com/invictrae/fsconventions/commit/016ece6122475c211a6018c6cefe4901eec906c6))
- **config:** add lockfile rules and quoted key segments ([`eb541c5`](https://github.com/invictrae/fsconventions/commit/eb541c5c0b5d31db3a906b6de9ddb9179d977a88))
- validate version targets and render planned release sections ([`00da958`](https://github.com/invictrae/fsconventions/commit/00da958e7e1b30ee3d083d991ef6055e4d35bedf))
- validate tag templates and configured bumps ([`21438e7`](https://github.com/invictrae/fsconventions/commit/21438e7f902b72deca40cef202cb6d5ffd69bf7b))
- select tag versions and classify bumps ([`232d813`](https://github.com/invictrae/fsconventions/commit/232d813ed5e1c04cc192ea65a086cf14ebf24684))
- reject escaping paths for every package file ([`7904bb1`](https://github.com/invictrae/fsconventions/commit/7904bb107b8ab9bdb70424886b95287be1d9d019))
- resolve declared packages against the repository root ([`666b1eb`](https://github.com/invictrae/fsconventions/commit/666b1ebfba7ee249a4d43c826e0e5f1568c4d89a))
- reject duplicate, nested, and escaping package paths ([`49240a0`](https://github.com/invictrae/fsconventions/commit/49240a02fc517021512e3a365c630e21f9c7d265))
- reject unmapped and doubly mapped changelog types ([`7a371fc`](https://github.com/invictrae/fsconventions/commit/7a371fc47c185e015acbb247df409ab831371c60))
- load and validate conventions.toml ([`9eac05e`](https://github.com/invictrae/fsconventions/commit/9eac05e2f187de1b0cce0237f122089b289c34a1))
- add the diagnostic type ([`366efb4`](https://github.com/invictrae/fsconventions/commit/366efb48ee9641af5fdf69ce076b750dc9e9a44d))
- parse conventional commit headers ([`45932fe`](https://github.com/invictrae/fsconventions/commit/45932fef5a45f176c8982873940b6b83c8c70ff7))

### Changed

- **BREAKING** **config:** drop package manifest field and enum ([`2c3eb16`](https://github.com/invictrae/fsconventions/commit/2c3eb167843e0ef137d2e9c27048da6ecb3199e0))
- remove the unused bump explanation ([`a04db46`](https://github.com/invictrae/fsconventions/commit/a04db46341e0d755f5e3ce1a8f88d59d79b2d232))

### Fixed

- advance past a template placeholder ([`1c83bd3`](https://github.com/invictrae/fsconventions/commit/1c83bd35b4ff622abd965eb152095082062cb561))
- restore a target that a revert of a revert restores ([`6726c00`](https://github.com/invictrae/fsconventions/commit/6726c00882be459bb2f2633b2ef53f13f7fb6775))
- report the nested package path and a file in its place ([`95efa02`](https://github.com/invictrae/fsconventions/commit/95efa02b43eb4e6ce3edd8f0697ac2b42ddbb55b))

