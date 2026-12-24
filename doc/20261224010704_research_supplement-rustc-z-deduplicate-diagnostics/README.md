# Research Supplement: `rustc -Z deduplicate-diagnostics`

- **Batch**: `21513-b609` (`Track I`, cells `I805-I807`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - The Rust Unstable Book: `deduplicate_diagnostics` -- https://doc.rust-lang.org/unstable-book/compiler-flags/deduplicate-diagnostics.html
  - `rustc_errors/src/lib.rs` -- https://github.com/rust-lang/rust/blob/master/compiler/rustc_errors/src/lib.rs
  - `rustc_session/src/options.rs` -- https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html

## 1. Flag Contract and Defaults

`-Z deduplicate-diagnostics=<yes|no>` is an internal, nightly-only `rustc` compiler flag with no public stabilization tracking issue. In `rustc_session::options`, it is defined as:

- Type: `bool` parsed with `parse_bool`
- Default: `true` (`yes`) -- identical diagnostics emitted multiple times during compilation are reported only once.
- Tracking: `[UNTRACKED]` (changes to this flag do not invalidate incremental compilation artifacts on their own).

## 2. Diagnostic Context Behavior

Inside `rustc_errors`, `DiagCtxtInner` exposes `pub deduplicate_diagnostics: bool`. During normal compilation (`yes`), the emitter suppresses subsequent diagnostics that match a previously emitted diagnostic so users are not flooded when multiple queries, trait-solver passes, or macro expansions hit the same error.

When disabled with `-Z deduplicate-diagnostics=no`, `rustc` emits every occurrence and appends the explicit note:

```text
= note: duplicate diagnostic emitted due to `-Z deduplicate-diagnostics=no`
```

## 3. Compiler Development and UI Testing Role

The primary consumers of `-Z deduplicate-diagnostics=no` are `rustc` developers and the `tests/ui/` test suite:

- **Detecting Redundant Error Paths**: Running UI tests with deduplication disabled surfaces hidden duplicate emissions caused by overlapping validation passes or trait-solver retries (such as delegation and associated-type bound checks).
- **Explicit Test Opt-In**: Individual UI tests that intentionally verify deduplicated output pin `//@ compile-flags: -Z deduplicate-diagnostics=yes` in their test headers.
