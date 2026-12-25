# Track I Supplement (I49-I51): LLVM Source-Based Code Coverage & cargo-llvm-cov in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Testing, Verification & Quality Engineering) -- `I49`, `I50`, `I51`
- **Created**: 2026-12-12T02:03:00Z

## 1. Scope & Motivation

Rust supports compiler-native LLVM source-based code coverage via
`-C instrument-coverage`, injecting exact MIR-level execution counters and source
coverage maps directly into compiled binaries. Unlike sampling or DWARF line-table
tools, LLVM source-based coverage accurately tracks inline functions, macros, and
sub-line regions. `cargo-llvm-cov` wraps this pipeline cleanly for local and CI use.

## 2. How LLVM Source-Based Coverage Works (`I49`)

When compiled with `-C instrument-coverage`, `rustc`:

1. Injects `llvm.instrprof.increment` counter updates at MIR control-flow edges.
2. Embeds an LLVM Coverage Map (mapping counter IDs to exact file/line/column
   regions) in the binary's data section and enables `v0` symbol mangling.
3. Writes raw counter profiles (`.profraw`, configurable via `LLVM_PROFILE_FILE`)
   when the instrumented test binary terminates cleanly.
4. Uses `llvm-profdata` and `llvm-cov` (bundled in the `llvm-tools` rustup component)
   to merge profiles and emit HTML, LCOV, Cobertura, or JSON summaries.

Primary references:

- The rustc book -- Instrumentation-based Code Coverage: https://doc.rust-lang.org/rustc/instrument-coverage.html
- Rust Compiler Dev Guide -- LLVM source-based code coverage: https://rustc-dev-guide.rust-lang.org/llvm-coverage-instrumentation.html
- `cargo-llvm-cov` repository & documentation: https://github.com/taiki-e/cargo-llvm-cov

## 3. Practical `cargo-llvm-cov` Workflow (`I50`)

- **Nextest Compatibility**: `cargo llvm-cov nextest` pairs fast process-per-test
  execution with accurate profile merging across parallel test binaries.
- **Test Exclusion**: `cargo-llvm-cov` automatically excludes `tests/` directories and
  `*_tests.rs` files from coverage denominators so integration test harnesses do not
  distort library coverage metrics.
- **LCOV & Editor Integration**: Running `cargo llvm-cov --lcov --output-path lcov.info`
  feeds both CI diff-coverage reports and local IDE gutter highlights without
  rebuilding separate debug artifacts.
- **Branch & Doctest Coverage**: Line and region coverage work on stable Rust;
  optional branch coverage and doctest coverage flags (`--branch`, `--doctests`)
  require nightly toolchains where deeper control-flow auditing is needed.

## 4. Coverage Discipline & Guardrails for ID (`I51`)

1. **Focus on Diff Coverage & Critical Modules**: Track coverage trends on security
   boundaries, parsers, and state machines rather than enforcing a blanket 100%
   repository-wide threshold that encourages low-value assertion-free tests.
2. **Pair Coverage with Invariants**: Line coverage proves code _executed_, not that
   its outputs were checked -- pair coverage reports with property tests, differential
   oracles, and snapshot assertions.
3. **Isolate Coverage Target Directory**: Keep coverage builds in their dedicated
   target directory (`target/llvm-cov-target`) so normal `cargo test` incremental
   caches are not invalidated by `-C instrument-coverage` flags.
4. **Pair Coverage with Invariants**: Line coverage proves code _executed_, not that
