# SemVer precedence

Pure Roc parsing and precedence for exact [Semantic Versioning 2.0.0](https://semver.org/) strings. Assign the package alias `semver` (see [package.roc](package.roc)), then `import semver.Semver` ([Semver.roc](Semver.roc)).

- `Semver.parse("1.2.3-rc.1+build.7")` validates the complete string and returns its precedence fields. Build metadata is not retained.
- `Semver.compare("1.2.3-rc.1", "1.2.3")` returns `Ok(Older)`. The result distinguishes malformed left and right operands.
- `Semver.format(version)` renders a parsed `Version` back to its canonical core and prerelease string (without build metadata).
- `Semver.is_prerelease(version)` and `Semver.is_stable(version)` classify parsed versions (`is_stable` requires `major != "0"` and no prerelease identifiers).
- Numeric components are compared without integer conversion, including components larger than a machine integer. Each operand is limited to 512 UTF-8 bytes.

`Semver.change(left, right)` reports the highest changed component and
the left version's precedence relative to the right. Build-only changes
are equivalent. A move from a prerelease to its matching final version
changes prerelease precedence, not the core numbers. This describes two
exact versions; it does not recommend a release bump or change any tags.

The exact parser does not permit loose prefixes, partial versions, or whitespace.
The consumer pins exact ordering and malformed cases.

## Single ranges

`import semver.VersionRange` ([VersionRange.roc](VersionRange.roc)) to evaluate one expression using
[npm-style range rules](https://github.com/npm/node-semver#ranges):

- `VersionRange.highest("^1.2.3", ["1.2.3", "1.9.0", "2.0.0"])` returns `Ok(Found("1.9.0"))`.
- Exact, caret, tilde, trailing wildcard or bare partial versions, and a single
  space-delimited hyphen range are supported. Disjunctions and surrounding
  whitespace are not accepted by the single-range methods.
- A prerelease can qualify only if an explicit prerelease bound names that same
  major/minor/patch tuple. An exact match ignores build metadata.
- Empty or unsupported ranges and malformed candidate versions are errors;
  no qualifying candidate is `Ok(NoMatch)`. Equal precedence keeps the earlier
  input, including versions differing only in build metadata.

## Comparator sets

A set can contain one to eight explicitly operated, complete versions separated
by one ASCII space. For example, `>=1.2.3 <2.0.0` includes 1.2.3 but not 2.0.0.
Supported operators are `>`, `>=`, `<`, `<=`, and `=`. Every comparator must
match. Build metadata does not affect precedence; a prerelease is eligible
only if at least one comparator names a prerelease of its exact
major/minor/patch tuple. Partial operands, mixed shorthand and loose whitespace
are not supported; each set retains the 1027-byte single-range limit.

## Alternatives

Use `VersionRange.satisfies_any` or `highest_any` for one to eight single
expressions separated by the literal `||`, up to 4096 UTF-8 bytes in
total. For example, `highest_any("^1.2.3 || ~3.1.0", ["1.9.9", "3.1.7", "3.2.0"])`
selects 3.1.7. Every branch must validate even when the first would match.
Each branch, including a comparator set, admits prereleases independently.
A matching branch cannot lend its prerelease eligibility to another branch.
Loose spacing remains unsupported.

`VersionRange.matching_any` returns all qualifying input versions in input order,
preserving build metadata and repeated inputs. A version matching multiple
branches appears once per input. A malformed range or candidate produces an
error rather than a partial list.

Use `VersionRange.partition_any` to obtain both `matching` and `excluded`
in input order, retaining duplicates and original build metadata in each list.
A rejected prerelease belongs in `excluded`; malformed input refuses both
lists. Each alternative still applies its own prerelease eligibility, and
an empty candidate list still validates the entire range.

For large version lists, `VersionRange.partition_bounded` takes a maximum
candidate count. It validates the range first, then refuses an oversized
list before parsing its candidates. It returns no partial results.

Use `VersionRange.lowest_any` to test the oldest compatible candidate in an
existing list. Like `highest_any`, it retains the first input at equal
precedence and rejects invalid input even after finding a match. It does not
synthesize versions that are absent from the list.

Run the package inline tests and consumer suite from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-semver/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-semver/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-semver/tests/package.roc
```

The [test manifest](tests/package.roc) runs [Consumer](tests/Consumer.roc) (22 `expect` assertions),
[RangeConsumer](tests/RangeConsumer.roc) (92), [SemverBoundary1533z](tests/SemverBoundary1533z.roc) (5),
[SemverRange0629z](tests/SemverRange0629z.roc) (6), and [VersionRange1820z](tests/VersionRange1820z.roc) (26) — 151 consumer
assertions alongside 92 inline `expect` assertions in [Semver.roc](Semver.roc) (62) and
[VersionRange.roc](VersionRange.roc) (30), for 243 total.

`VersionRange.explain_any(range, candidate)` reports `Matched`,
`OutsideRange`, or `PrereleaseExcluded` for existing range expressions.
It distinguishes a prerelease that meets some branch's bounds but is
not admitted by that branch's prerelease policy. A match in any other
branch wins. Invalid range and version inputs remain separate errors.

`VersionRange.explain_bounded(range, candidates, maximum)` reports the same
reasons for a batch, preserving original order, metadata and repeated
inputs. It validates the whole range first and rejects an oversized list
before parsing candidates. A malformed candidate rejects the batch without
partial results.

`Semver.bump_core(text, CorePart.Major|Minor|Patch)` previews an explicit
numeric increment and resets lower core components to zero. It drops
prerelease and build metadata; for example, a patch bump from `1.2.3-rc.1`
is `1.2.4`, not promotion to `1.2.3`. Decimal carry is exact even beyond
machine-sized integers, and the result must still fit the 512-byte
version limit. This does not choose a bump, create a tag, or publish.

`Semver.release_core(text)` returns the strictly validated numeric core
with prerelease and build metadata removed, without incrementing a field.
For example, `1.2.3-rc.1+ci.7` previews as `1.2.3`, whereas a patch
`bump_core` previews `1.2.4`. Neither API tags or publishes anything.

`VersionRange.compare_bounded(before, after, candidates, maximum)` reports
whether each supplied version matches the old and new expressions. Rows
preserve input order, metadata and repeated candidates. It validates both
expressions before checking the candidate budget and rejects the whole
comparison on malformed versions. This is not a claim that two ranges are
equivalent for versions outside the supplied list.

`VersionRange.compare_counts_bounded` summarizes those same bounded
candidates as added, removed, retained, or excluded by both ranges.
Repeated candidates count separately. The same validation order and
errors apply, and this does not establish compatibility for versions
outside the candidate set.

## Additional exported helpers and nominal types

- `Semver.compare_parsed(left, right)`: compares two already-parsed `Version`
  values without string reparsing and returns `Precedence` (`Older`, `Same`,
  `Newer`).
- `Semver` nominal types: `CorePart` (`Major`, `Minor`, `Patch`),
  `BumpFailure` (`InvalidVersion`, `ResultTooLong`), `ChangeKind`
  (`Major`, `Minor`, `Patch`, `Prerelease`, `Equivalent`), and
  `ListFailure` (`EmptyList`, `TooManyVersions`, `InvalidVersionAt(U64)`).
- `Semver.highest(versions)` and `Semver.lowest(versions)`
  (`Try(Str, ListFailure)`): select the highest- or lowest-precedence
  version among 1 to 256 candidates, keeping the earliest candidate on
  ties and returning `Err(ListFailure.InvalidVersionAt(index))` on the
  first malformed entry.
- `VersionRange.highest_bounded(range, candidates, maximum)` and
  `VersionRange.lowest_bounded(range, candidates, maximum)`: validate every
  range alternative first, then enforce the caller's candidate budget before
  selecting the highest or lowest matching candidate (returning
  `Try(Selection, CandidateBudgetFailure)`).
- Additional bounded `VersionRange` filter, count, and comparison helpers:
  `matching_bounded(range, candidates, maximum)` (`Try(List(Str), CandidateBudgetFailure)`),
  `excluding_bounded(range, candidates, maximum)` (`Try(List(Str), CandidateBudgetFailure)`),
  `count_matching_bounded(range, candidates, maximum)` (`Try(U64, CandidateBudgetFailure)`),
  `count_excluding_bounded(range, candidates, maximum)` (`Try(U64, CandidateBudgetFailure)`),
  `has_match_bounded(range, candidates, maximum)` (`Try(Bool, CandidateBudgetFailure)`),
  `all_match_bounded(range, candidates, maximum)` (`Try(Bool, CandidateBudgetFailure)`),
  `explain_counts_bounded(range, candidates, maximum)` (`Try(ExplanationCounts, CandidateBudgetFailure)`),
  `ranges_agree_bounded(before, after, candidates, maximum)` (`Try(Bool, CompareFailure)`,
  true when `added == 0` and `removed == 0`), `is_narrowing_bounded(before, after, candidates, maximum)`
  (`Try(Bool, CompareFailure)`, true when `added == 0`), and
  `is_widening_bounded(before, after, candidates, maximum)` (`Try(Bool, CompareFailure)`,
  true when `removed == 0`).
- `VersionRange` nominal types: `Explanation` (`Matched`, `OutsideRange`,
  `PrereleaseExcluded`), `ExplainedCandidate` (`{ candidate, explanation }`),
  `ComparedCandidate` (`{ candidate, before_matches, after_matches }`),
  `CompareFailure` (`InvalidBefore`, `InvalidAfter`, `InvalidCandidate`,
  `CandidateLimit`), and `ComparisonCounts` (`{ added, removed, retained,
excluded }`).
- Additional `VersionRange` summary type: `ExplanationCounts`
  (`{ matched, outside_range, prerelease_excluded }`).
- Additional `Semver` comparison, classification, and transformation helpers:
  `is_valid(text)`, `is_equal(left, right)`, `is_newer(left, right)`,
  `is_older(left, right)`, `max(left, right)`, `min(left, right)`,
  `is_compatible_major(left, right)` (false for `0.x.y`),
  `is_compatible_minor(left, right)` (matches same major and minor including
  `0.x.y`), `build_metadata(text)` (returns validated dot-separated build
  metadata identifiers or `[]` when absent), `strip_prerelease(version)`, and
  `prerelease_tag(text)` (returns the leading prerelease identifier or
  `Err(NoPrerelease)`), `in_range(version, min_ver, max_ver)`
  (`Try(Bool, [InvalidVersion, InvalidMin, InvalidMax])`, returns
  `Ok(Bool.False)` when `min_ver > max_ver`), `clamp(version, min_ver, max_ver)`
  (`Try(Str, [InvalidVersion, InvalidMin, InvalidMax, InvertedBounds])`,
  preserving the winning operand's spelling), `has_build_metadata(text)`
  (`Try(Bool, [InvalidVersion])`), `strip_build_metadata(text)`
  (`Try(Str, [InvalidVersion])`), `is_development(version)` (`Bool`, true
  for `0.y.z` releases where `major == "0"`), `compare_core(left, right)`
  (`Try(Precedence, [InvalidLeft, InvalidRight])`, comparing only
  `MAJOR.MINOR.PATCH` cores), `same_core(left, right)`
  (`Try(Bool, [InvalidLeft, InvalidRight])`), and
  `prerelease_identifiers(text)` (`Try(List(Str), [InvalidVersion])`,
  returning validated dot-separated prerelease identifiers or `[]` for
  stable versions).
- Additional `Semver` core and prerelease helpers: `is_zero(version)`
  (`Bool`, true when `major`, `minor`, and `patch` are all `"0"`),
  `has_prerelease(text)` (`Try(Bool, [InvalidVersion])`), `next_stable(text)`
  (`Try(Str, BumpFailure)`, promoting a prerelease to its `X.Y.Z` core
  or bumping patch if already stable), and `compare_prerelease_only(left, right)`
  (`Try(Precedence, [InvalidLeft, InvalidRight])`, comparing only
  prerelease precedence with stable greater than prerelease).
- Additional `VersionRange` single-range and query helpers:
  `satisfies(range, candidate)`, `lowest(range, candidates)`,
  `is_valid_range(range)` (validates single expressions and `" || "`
  alternatives), `alternative_count(range)` (returns 1..8 branches or
  `Err(InvalidRange)`), `count_matching(range, candidates)`,
  `has_match(range, candidates)`, `all_match(range, candidates)`, and
  `excluding_any(range, candidates)` (returns excluded candidates in
  input order).

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-semver/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-semver/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-semver/tests/package.roc
```

- [package.roc](package.roc) exports `[Semver, VersionRange]` with zero package dependencies and `92` inline `expect` assertions (`62` in [Semver.roc](Semver.roc) and `30` in [VersionRange.roc](VersionRange.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `semver` alias (`package [Consumer, RangeConsumer, SemverBoundary1533z, SemverRange0629z, VersionRange1820z] { semver: "../package.roc" }`) and runs `151` consumer `expect` assertions (`22` in [tests/Consumer.roc](tests/Consumer.roc), `92` in [tests/RangeConsumer.roc](tests/RangeConsumer.roc), `5` in [tests/SemverBoundary1533z.roc](tests/SemverBoundary1533z.roc), `6` in [tests/SemverRange0629z.roc](tests/SemverRange0629z.roc), and `26` in [tests/VersionRange1820z.roc](tests/VersionRange1820z.roc)) — `243` total across package and consumer tests.

## Host ABI & Platform Contract

`id-semver` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Semver, VersionRange]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
