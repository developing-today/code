# `rustc` Unstable Flag `-Z macro-stats`

- **Batch**: `21513-b535` (`offset-producer-seat`, Track I, cells `I709-I711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book -- `macro-stats`, `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/macro-stats.html`

## 1. Overview and Purpose

`-Z macro-stats` is an unstable nightly `rustc` compiler flag that prints a summary table to `stderr` at the end of macro expansion reporting **how many times each macro was invoked** and **how much code (bytes and lines) each macro generated**.

In large Rust workspaces, heavy procedural macros (`serde::Serialize`/`Deserialize`, `clap::Parser`, `sqlx`, `async_trait`, `proptest`) and recursive `macro_rules!` expansions often dominate front-end parsing, name resolution, type checking, and MIR/LLVM codegen time. `-Z macro-stats` makes hidden code amplification visible without manually running `cargo expand` across every module.

## 2. Usage Pattern

Run against a single crate or workspace package using nightly `cargo rustc`:

```sh
cargo +nightly rustc -p my-crate -- -Z macro-stats
```

Or across an entire workspace build via `RUSTFLAGS` (note that `RUSTFLAGS` prints one table per compiled crate):

```sh
RUSTFLAGS="-Z macro-stats" cargo +nightly check --workspace
```

## 3. Interpreting the Output Table

`-Z macro-stats` categorizes expansions by macro kind (for example, `bang!` declarative/proc macros, `#[derive(...)]`, and `#[attr]` attribute macros) and reports per-macro metrics:

| Metric                 | Meaning                                                                                                       |
| ---------------------- | ------------------------------------------------------------------------------------------------------------- |
| **Macro Name / Kind**  | Distinguishes `macro_rules!`, `proc-macro` bang macros, `derive` macros, and attribute macros.                |
| **Uses (Invocations)** | Total number of expansion sites for that macro in the crate.                                                  |
| **Lines**              | Total lines of pretty-printed expanded token output generated across all invocations.                         |
| **Avg Lines / Use**    | Average expansion size per invocation -- highlights macros with unexpectedly large per-item boilerplate.      |
| **Bytes**              | Total UTF-8 byte volume of expanded tokens, closely correlating with downstream parser and type-checker work. |

## 4. Triage Workflow for Slow Rust Builds

1. **Pair with `-Z time-passes` or `cargo build --timings`**: Identify the slowest crate in the build graph first, then run `cargo +nightly rustc -p <crate> -- -Z macro-stats` to see whether macro expansion bloat is driving front-end or codegen time.
2. **Target High-Byte Outliers**:
   - Replace recursive TT-muncher `macro_rules!` with simpler non-recursive patterns or small helper functions.
   - Gate expensive `#[derive(...)]` traits (such as `Debug`, `Serialize`, `JsonSchema`) behind optional Cargo features when only needed in tests or CLI binaries.
   - Split monolithic `include!`/macro-generated tables into separate crates or compile-time `phf`/const data structures.
3. **Avoid Confusing Expansion Bytes with Runtime Binary Size**: Monomorphized generic functions expanded by a small macro can still produce large LLVM IR, while large `#[cfg(test)]` macro expansions affect only test builds.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify the Rust Unstable Book URL (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/macro-stats.html`), and confirm flag name against nightly `rustc -Z help`.
