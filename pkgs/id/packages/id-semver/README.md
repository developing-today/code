# SemVer precedence

Pure Roc parsing and precedence for exact [Semantic Versioning 2.0.0](https://semver.org/) strings. Assign the package alias `semver`, then `import semver.Semver`.

- `Semver.parse("1.2.3-rc.1+build.7")` validates the complete string and returns its precedence fields. Build metadata is not retained.
- `Semver.compare("1.2.3-rc.1", "1.2.3")` returns `Ok(Older)`. The result distinguishes malformed left and right operands.
- Numeric components are compared without integer conversion, including components larger than a machine integer. Each operand is limited to 512 UTF-8 bytes.

The exact parser does not permit loose prefixes, partial versions, or whitespace.
The consumer pins exact ordering and malformed cases.

## Single ranges

`import semver.VersionRange` to evaluate one expression using
[npm-style range rules](https://github.com/npm/node-semver#ranges):

- `VersionRange.highest("^1.2.3", ["1.2.3", "1.9.0", "2.0.0"])` returns `Ok(Found("1.9.0"))`.
- Exact, caret, tilde, trailing wildcard or bare partial versions, and a single
  space-delimited hyphen range are supported. Compound sets such as `>=1 <2`,
  disjunctions, and surrounding whitespace are not accepted.
- A prerelease can qualify only if an explicit prerelease bound names that same
  major/minor/patch tuple. An exact match ignores build metadata.
- Empty or unsupported ranges and malformed candidate versions are errors;
  no qualifying candidate is `Ok(NoMatch)`. Equal precedence keeps the earlier
  input, including versions differing only in build metadata.

## Alternatives

Use `VersionRange.satisfies_any` or `highest_any` for one to eight single
expressions separated by the literal ` || `, up to 4096 UTF-8 bytes in
total. For example, `highest_any("^1.2.3 || ~3.1.0", ["1.9.9", "3.1.7", "3.2.0"])`
selects 3.1.7. Every branch must validate even when the first would match.
Each branch admits prereleases independently under the same single-range
rules. Comparator conjunctions and loose spacing remain unsupported.
The original single-range methods are unchanged.

```sh
cd pkgs/id && roc test packages/id-semver/tests/package.roc
```
