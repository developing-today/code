# Track I Supplement (I46-I48): Snapshot Testing, Golden-File Approval & Deterministic Normalization in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Testing, Verification & Quality Engineering) -- `I46`, `I47`, `I48`
- **Created**: 2026-12-12T01:32:00Z

## 1. Scope & Motivation

ID emits rich structured outputs across CLI subcommands, HTML/JSON rendering paths,
serialized document graphs, and diagnostic error reports. Hand-written `assert_eq!`
expectations become brittle whenever formatting evolves, while unreviewed golden-file
regeneration risks rubber-stamping subtle regressions. This supplement surveys three
complementary Rust snapshot ecosystems -- `insta`, `expect-test`, and `snapbox` -- and
defines deterministic normalization rules so golden artifacts remain stable across
hosts, timezones, temporary paths, and non-deterministic identifiers.

## 2. Tooling Comparison (`I46`)

| Dimension          | `insta`                                                                | `expect-test`                                                          | `snapbox`                                                               |
| ------------------ | ---------------------------------------------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| Primary strength   | Structured serialization (JSON, YAML, RON, Debug) + interactive review | Inline source-code snapshots (`expect![[...]]`) with `UPDATE_EXPECT=1` | CLI stdout/stderr, exit codes, and filesystem directory tree assertions |
| Storage model      | External `.snap` files or inline macros                                | Inline in `.rs` test source or external `expect_file!`                 | Inline string literals or `.stdout`/`.stderr`/directory fixtures        |
| Review workflow    | `cargo insta review` interactive diff & accept/reject                  | `git diff` after `UPDATE_EXPECT=1 cargo test`                          | `SNAPSHOTS=overwrite cargo test` + `git diff`                           |
| Built-in redaction | Path-based JSON/YAML selectors + regex/closure redactors               | Manual normalization helpers before `.assert_eq()`                     | Wildcard/elision patterns (`[..]`, `[EXE]`, `[ROOT]`)                   |
| Best fit in ID     | API payloads, rendered AST/IR dumps, structured diagnostics            | Parser/compiler/CRDT unit tests where locality aids review             | End-to-end `id` CLI integration tests and workspace fixtures            |

Primary references:

- `insta` documentation: https://insta.rs/docs/
- `insta` redactions reference: https://insta.rs/docs/redactions/
- `expect-test` crate documentation: https://docs.rs/expect-test/latest/expect_test/
- `expect-test` repository: https://github.com/rust-analyzer/expect-test
- `snapbox` crate documentation: https://docs.rs/snapbox/latest/snapbox/

## 3. Deterministic Normalization & Redaction Rules (`I47`)

Golden files fail in CI whenever dynamic runtime state leaks into captured output.
Every snapshot test in ID should normalize inputs through a shared deterministic
pipeline before assertion:

1. **Timestamps & Wall Clocks**: Scrub RFC 3339 timestamps, Unix epoch counters, and
   elapsed-duration suffixes (`12.4ms`) into stable placeholders (`[TIMESTAMP]`,
   `[DURATION]`) using `insta` redactions or a shared `normalize_output()` helper.
2. **Identifiers & Content Hashes**: Replace random UUIDs, ephemeral peer IDs, and
   ephemeral local ports (`127.0.0.1:54321`) with sequential deterministic tokens
   (`[UUID_1]`, `[PORT]`), while preserving deterministic content-addressed hashes
   (such as BLAKE3 blob digests) when the hash itself is under test.
3. **Filesystem Paths & Platform Separators**: Canonicalize temporary workspace roots
   to `[ROOT]` and normalize `\` to `/` on Windows so snapshots stay cross-platform.
4. **Map Ordering**: Serialize `HashMap` fields through `BTreeMap` or `insta`'s
   `sort_maps` setting so Rust's randomized `RandomState` hasher never causes flaky
   key-order diffs.
5. **ANSI Escape Codes**: Explicitly force color off (`NO_COLOR=1`) for semantic
   snapshots, and isolate styled terminal output into dedicated ANSI snapshot tests.

## 4. Approval Workflow & Review Guardrails (`I48`)

To prevent blind snapshot acceptance during code review:

- **CI Enforcement**: Run tests with `INSTA_UPDATE=no` (default in CI) and forbid
  committed `.snap.new` files via a repository check.
- **Scoped Updates**: Separate mechanical formatting updates from behavioral commits
  so reviewers can inspect `.snap` diffs without noise.
- **Inline vs. External Threshold**: Prefer `expect-test` inline snapshots for outputs
  under ~40 lines (keeping test input and expected output visible side-by-side in one
  review hunk) and external `.snap` / `snapbox` fixtures for larger HTML/JSON payloads.
- **Invariant Pairing**: Pair snapshot tests with explicit structural assertions
  (e.g., valid JSON schema, non-zero exit code, expected status code) so a snapshot
  cannot silently encode a broken error state as the new baseline.

## 5. Actionable Recommendations for ID

1. Standardize `expect-test` for fast unit-level parser, markdown, and link-graph
   tests where concise inline expectations speed up PR review.
2. Use `insta` with `sort_maps` and a shared redaction preset for HTTP/JSON API
   responses and serialized metadata documents.
3. Use `snapbox` for `id` CLI integration tests to assert exit codes, stdout/stderr,
   and generated directory layouts with built-in `[..]` and `[ROOT]` elisions.
4. Keep golden-file updates out of unrelated refactoring PRs and verify zero leftover
   `.snap.new` artifacts in CI.
   | Dimension | `insta` | `expect-test` | `snapbox` |
   | --- | --- | --- | --- |
   | Primary strength | Structured serialization (JSON, YAML, RON, Debug) + interactive review | Inline source-code snapshots (`expect![[...]]`) with `UPDATE_EXPECT=1` | CLI stdout/stderr, exit codes, and filesystem directory tree assertions |
   | Storage model | External `.snap` files or inline macros | Inline in `.rs` test source or external `expect_file!` | Inline string literals or `.stdout`/`.stderr`/directory fixtures |
   | Review workflow | `cargo insta review` interactive diff & accept/reject | `git diff` after `UPDATE_EXPECT=1 cargo test` | `SNAPSHOTS=overwrite cargo test` + `git diff` |
   | Built-in redaction | Path-based JSON/YAML selectors + regex/closure redactors | Manual normalization helpers before `.assert_eq()` | Wildcard/elision patterns (`[..]`, `[EXE]`, `[ROOT]`) |
   | Best fit in ID | API payloads, rendered AST/IR dumps, structured diagnostics | Parser/compiler/CRDT unit tests where locality aids review | End-to-end `id` CLI integration tests and workspace fixtures |
