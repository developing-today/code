# SemVer precedence

Pure Roc parsing and precedence for exact [Semantic Versioning 2.0.0](https://semver.org/) strings. Assign the package alias `semver`, then `import semver.Semver`.

- `Semver.parse("1.2.3-rc.1+build.7")` validates the complete string and returns its precedence fields. Build metadata is not retained.
- `Semver.compare("1.2.3-rc.1", "1.2.3")` returns `Ok(Older)`. The result distinguishes malformed left and right operands.
- Numeric components are compared without integer conversion, including components larger than a machine integer. Each operand is limited to 512 UTF-8 bytes.

This package does not evaluate npm ranges or permit loose prefixes, partial versions, or whitespace. The consumer pins the ordering examples and malformed cases.

```sh
cd pkgs/id && roc test packages/id-semver/tests/package.roc
```
