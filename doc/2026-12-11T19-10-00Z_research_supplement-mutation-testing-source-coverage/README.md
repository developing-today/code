# Research Supplement: Mutation Testing and Source-Based Code Coverage in Rust (Track I: I34-I36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I34 LLVM source-based code coverage in rustc, I35 cargo-llvm-cov branch and region reporting workflows, I36 cargo-mutants mutation testing for assertion strength on security-critical paths)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

High line-coverage percentages can still hide weak test suites that execute code without asserting on its results, particularly in capability checks, state-machine transitions, and parser boundary conditions:

1. How does `rustc`'s LLVM source-based coverage (`-C instrument-coverage`) improve accuracy over legacy gcov line counters?
2. How does `cargo-llvm-cov` streamline region, function, and branch coverage aggregation across Rust workspaces?
3. How does `cargo-mutants` inject targeted AST mutations to measure whether unit and integration tests actually catch real logic regressions?

## 2. Primary Source Findings

### 2.1 LLVM Source-Based Code Coverage in `rustc` (I34)

`rustc` supports LLVM source-based instrumentation via `-C instrument-coverage`, mapping execution counters directly to AST regions rather than coarse machine-instruction lines (see [rustc Instrument Coverage Guide](https://doc.rust-lang.org/rustc/instrument-coverage.html) and [LLVM Source-Based Code Coverage](https://clang.llvm.org/docs/SourceBasedCodeCoverage.html)).

- **Region precision**: Inline closures, short-circuiting `&&` / `||` guards, and `?` early-return branches appear as distinct regions, exposing untested error paths that line-only metrics mark as covered.

### 2.2 Workspace Reporting with `cargo-llvm-cov` (I35)

`cargo-llvm-cov` wraps `rustc` instrumentation, `llvm-profdata`, and `llvm-cov` into a single Cargo subcommand supporting multi-crate workspaces, `nextest` integration, HTML reports, and LCOV/JSON summaries for CI diff gating (see [taiki-e/cargo-llvm-cov Repository](https://github.com/taiki-e/cargo-llvm-cov)).

- **Incremental adoption**: Rather than enforcing an arbitrary global percentage, teams track region coverage on newly modified files and critical security/storage crates where untested error branches carry high defect risk.

### 2.3 Assertion Strength via `cargo-mutants` (I36)

`cargo-mutants` systematically mutates Rust functions (for example flipping boolean return values, replacing arithmetic operators, or inverting comparison predicates), recompiles incrementally, and runs the test suite to see whether tests fail ("caught") or still pass ("missed") (see [cargo-mutants Documentation](https://mutants.rs/) and [sourcefrog/cargo-mutants Repository](https://github.com/sourcefrog/cargo-mutants)).

- **Targeted scoping**: Running mutation testing across an entire large workspace is slow; scoping `cargo-mutants` to git diffs (`--in-diff`) or high-assurance modules (capability evaluators, codec parsers, permission filters) keeps runtime to a few minutes while catching missing assertions.

## 3. Comparative Summary

| Technique                    | Primary Metric            | Runtime Cost                  | Main Gap Addressed                             |
| ---------------------------- | ------------------------- | ----------------------------- | ---------------------------------------------- |
| LLVM source-based coverage   | AST regions and branches  | Low (single test run)         | Unexecuted error and branch paths              |
| `cargo-llvm-cov` diff gating | Per-PR region coverage    | Low                           | Silent coverage regressions on new code        |
| `cargo-mutants` (scoped)     | Caught vs. missed mutants | Moderate (incremental builds) | Executed lines with weak or missing assertions |

## 4. Design Takeaways for ID

1. **Use AST region coverage via `cargo-llvm-cov`**: Measure region and branch execution on ID's core protocol, storage, and capability crates rather than relying on coarse line counts.
2. **Scope `cargo-mutants` to high-assurance boundaries**: Run scheduled or `--in-diff` mutation checks on authorization gates, cryptographic envelope validators, and state-machine invariants where a missed mutant indicates a real test blind spot.
3. **Treat coverage and mutants as diagnostic signals**: Focus engineering effort on eliminating missed mutants in critical invariants rather than chasing 100% coverage on trivial boilerplate.

## 5. References

1. [rustc Instrument Coverage Documentation](https://doc.rust-lang.org/rustc/instrument-coverage.html)
2. [LLVM Source-Based Code Coverage](https://clang.llvm.org/docs/SourceBasedCodeCoverage.html)
3. [taiki-e/cargo-llvm-cov GitHub Repository](https://github.com/taiki-e/cargo-llvm-cov)
4. [cargo-mutants Documentation](https://mutants.rs/)
5. [sourcefrog/cargo-mutants GitHub Repository](https://github.com/sourcefrog/cargo-mutants)
   | Technique | Primary Metric | Runtime Cost | Main Gap Addressed |
   | --- | --- | --- | --- |
   | LLVM source-based coverage | AST regions and branches | Low (single test run) | Unexecuted error and branch paths |
   | `cargo-llvm-cov` diff gating | Per-PR region coverage | Low | Silent coverage regressions on new code |
   | `cargo-mutants` (scoped) | Caught vs. missed mutants | Moderate (incremental builds) | Executed lines with weak or missing assertions |
