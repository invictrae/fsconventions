## [0.2.0](https://github.com/invictrae/fsconventions/compare/fsversion-v0.1.1...fsversion-v0.2.0) - 2026-12-09

### Added

- **init:** merge selected sections into an existing config ([`317a174`](https://github.com/invictrae/fsconventions/commit/317a174b58d0572510fefd12e921596c5e8645d1))

### Changed

- **BREAKING** **fsversion:** generate the config with the shared module ([`7463823`](https://github.com/invictrae/fsconventions/commit/746382397b0b90c5560a873a3db9c10741fae926))

### Fixed

- commit in the shared index test and update yanked serde ([`7a61a6d`](https://github.com/invictrae/fsconventions/commit/7a61a6d3d88da0293e95e4bb1a4a97d2f097bab2))

## [0.1.1](https://github.com/invictrae/fsconventions/compare/fsversion-v0.1.0...fsversion-v0.1.1) - 2026-12-04

### Fixed

- add crate readmes and crates.io keywords ([`ed36724`](https://github.com/invictrae/fsconventions/commit/ed36724e10e41ebd0191fa9c0f2f29e45e02213e))

## [0.1.0] - 2026-12-04

### Added

- **fsversion:** prompt for ecosystems during init ([`dd6ecb5`](https://github.com/invictrae/fsconventions/commit/dd6ecb53ef424e76973cb229afcd9d2b31b9648a))
- **fsversion:** add npm rules to the init template ([`5823a74`](https://github.com/invictrae/fsconventions/commit/5823a7454189836d9e55e5f76b8ec0a6ff039d14))
- **fsversion:** write npm lockfile and dependents rules ([`b348e26`](https://github.com/invictrae/fsconventions/commit/b348e26042083d9e48ab730c12ca3587313e13bb))
- **fsversion:** add npm detection to init ([`bca2644`](https://github.com/invictrae/fsconventions/commit/bca26443823b48366159c6333efd32b4090f8516))
- **fsversion:** add init for cargo repositories ([`4e34e9e`](https://github.com/invictrae/fsconventions/commit/4e34e9e4848606a7356efd9ac04e643d571da14a))
- **fsversion:** write lockfiles from declared rules ([`1390655`](https://github.com/invictrae/fsconventions/commit/13906551387a4c14519dfdfd2e6a9245714c442a))
- build version targets from declared package files ([`387775b`](https://github.com/invictrae/fsconventions/commit/387775badf0c48262fe4057a2ce402cb552901af))
- scan dependents from declared package sections ([`0409767`](https://github.com/invictrae/fsconventions/commit/0409767b01fedb2f62d9e70d8156ad2c0457517c))
- **config:** add lockfile rules and quoted key segments ([`eb541c5`](https://github.com/invictrae/fsconventions/commit/eb541c5c0b5d31db3a906b6de9ddb9179d977a88))
- create the release commit and annotated tag ([`e869b76`](https://github.com/invictrae/fsconventions/commit/e869b7645b5a31546dbc5b0eac5a47c090fc7d8c))
- report dependents whose range rejects the next version ([`e7b1e3f`](https://github.com/invictrae/fsconventions/commit/e7b1e3f93e10429a91f38fa4a72166e75391df21))
- write version targets and insert changelog sections ([`b28d1ae`](https://github.com/invictrae/fsconventions/commit/b28d1ae52a35f7ec59c292d17cc5bea67f23b679))
- validate version targets and render planned release sections ([`00da958`](https://github.com/invictrae/fsconventions/commit/00da958e7e1b30ee3d083d991ef6055e4d35bedf))
- plan the next version without writing ([`cf23aab`](https://github.com/invictrae/fsconventions/commit/cf23aaba9387cb450a9ad2635bd39cbc1b075624))

### Changed

- **BREAKING** **config:** drop package manifest field and enum ([`2c3eb16`](https://github.com/invictrae/fsconventions/commit/2c3eb167843e0ef137d2e9c27048da6ecb3199e0))
- **fsversion:** resolve dependents keys through the document module ([`2d40f74`](https://github.com/invictrae/fsconventions/commit/2d40f74780660cd3b80196e61ae9397560feddd8))
- **fsversion:** match lockfiles through the document module ([`661500e`](https://github.com/invictrae/fsconventions/commit/661500ee0226c55372f4357e745f0c53af14e6b6))
- **fsversion:** read targets through one document module ([`b1279f9`](https://github.com/invictrae/fsconventions/commit/b1279f98ad9b39aacd4bc9e953d41055ecf04fe6))
- simplify plan output and test style ([`d5607bf`](https://github.com/invictrae/fsconventions/commit/d5607bfd3372acec54d38f7a11d51e8b7ed636fe))

### Fixed

- **fsversion:** write init config to the normalized target ([`9256771`](https://github.com/invictrae/fsconventions/commit/92567718df648a660b74fd21b947426947a1d9b1))
- **fsversion:** derive release paths from plan steps ([`60874c1`](https://github.com/invictrae/fsconventions/commit/60874c15a678d320d2ed9c885067aafcdbad61ea))
- resolve release identity before writing ([`680b46c`](https://github.com/invictrae/fsconventions/commit/680b46c9a59c7ec6428f7f1210829ef97fccde6d))
- preserve comments and resume partial version writes ([`b43a75a`](https://github.com/invictrae/fsconventions/commit/b43a75adbbed20e40fd58b630899a580e4781c2b))
- report unmatched reverts ([`626203f`](https://github.com/invictrae/fsconventions/commit/626203fd9e8c1abcf4ac555ea8a8435d4a5c5d05))

