# Track I Supplement (I52-I54): Mutation Testing & cargo-mutants in Rust CI

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Testing, Verification, Fuzzing & Quality Engineering) -- `I52`, `I53`, `I54`
- **Created**: 2026-12-12T03:28:00Z

## 1. Scope & Motivation

High line coverage only proves that a line of code executed during tests; it does not
prove that any test assertion actually verified the line's behavior or side effects.
Mutation testing systematically injects small, realistic faults ("mutants") into
production code and re-runs the test suite to confirm that at least one test fails
("catches" the mutant).

## 2. Mutation Testing vs. Code Coverage (`I52`)

| Dimension              | Line / Branch Coverage                                                                                                 | Mutation Testing (`cargo-mutants`)                                                  |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **What It Measures**   | Whether a statement/branch executed during test runs                                                                   | Whether tests actually fail when function behavior or return values are altered     |
| **Blind Spot Example** | A function writing a file and returning `Result<()>` gets 100% line coverage even if no test inspects the written file | Mutating the body to return `Ok(())` immediately exposes an **uncaught mutant**     |
| **Toolchain Setup**    | Requires instrumentation flags (`-C instrument-coverage` / `llvm-cov`)                                                 | Runs standard `cargo` directly with no special compiler or toolchain setup          |
| **Runtime Cost**       | Single test-suite run (very fast)                                                                                      | Re-compiles and runs tests per mutant; mitigated via parallel jobs and diff-scoping |

Primary references:

- `cargo-mutants` documentation: https://mutants.rs/
- Mutation testing vs. code coverage (`cargo-mutants`): https://mutants.rs/vs-coverage.html

## 3. Practical CI Integration Patterns (`I53`)

Because running every mutant across an entire workspace on every commit can be slow,
effective Rust teams scope `cargo-mutants` to keep feedback fast and actionable:

- **PR Diff-Scoping**: Run `cargo mutants --in-diff <patch>` on pull requests so CI
  mutates only lines touched by the PR, keeping wall-clock time bounded to minutes.
- **Parallel Execution**: Use `--jobs` alongside `cargo-nextest` (when available) to
  test multiple mutants concurrently across CI cores.
- **Prioritized Triage**: Treat the uncaught-mutant list as a prioritized backlog of
  missing assertions -- focusing first on security-critical parsers, state machines,
  and storage/serialization invariants rather than logging or display formatting.

## 4. Quality-Gate Recommendations for ID (`I54`)

1. **Diff-Scoped Advisory Check on PRs**: Start with a non-blocking `cargo mutants`
   PR job scoped to changed files in core crates (`id` storage, auth, and sync logic)
   to surface missing assertions before merge.
2. **Scheduled Nightly Crate Sweeps**: Run broader crate-level sweeps nightly and track
   caught-vs-missed mutant ratios alongside coverage reports.
3. **Exclude Pure Boilerplate Explicitly**: Use `#[mutants::skip]` sparingly and only
   with a brief comment explaining why a function (e.g., diagnostic formatting or
   non-deterministic telemetry) is intentionally exempt.
   | Dimension | Line / Branch Coverage | Mutation Testing (`cargo-mutants`) |
   | --- | --- | --- |
   | **What It Measures** | Whether a statement/branch executed during test runs | Whether tests actually fail when function behavior or return values are altered |
   | **Blind Spot Example** | A function writing a file and returning `Result<()>` gets 100% line coverage even if no test inspects the written file | Mutating the body to return `Ok(())` immediately exposes an **uncaught mutant** |
   | **Toolchain Setup** | Requires instrumentation flags (`-C instrument-coverage` / `llvm-cov`) | Runs standard `cargo` directly with no special compiler or toolchain setup |
   | **Runtime Cost** | Single test-suite run (very fast) | Re-compiles and runs tests per mutant; mitigated via parallel jobs and diff-scoping |
