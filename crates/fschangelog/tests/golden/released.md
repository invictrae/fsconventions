## [2.0.0](https://github.com/invictrae/fscommit/compare/v1.2.3...v2.0.0) - 2026-10-31

### Added

- **BREAKING** **parser:** require explicit numeric units ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>))
- **BREAKING** drop legacy v0 grammar ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>), [#14](https://github.com/invictrae/fscommit/issues/14))
- **ui:** escape \[brackets\] and \*stars\* ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>))

### Changed

- split lexer from parser ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>))
- stream tokens instead of buffering ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>))

### Fixed

- **parser:** handle CRLF line endings ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>), [#21](https://github.com/invictrae/fscommit/issues/21))
- reject duplicate keys ([`<sha7>`](https://github.com/invictrae/fscommit/commit/<sha40>), [#12](https://github.com/invictrae/fscommit/issues/12))
