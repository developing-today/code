# Research Supplement: rustc -Z print-fuel Unstable Compiler Flag

- **Batch**: `21513-b644` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I850-I852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Rust Compiler Development Guide -- MIR Optimizations (`-Z fuel` / `-Z print-fuel`): https://rustc-dev-guide.rust-lang.org/mir/optimizations.html
  - Austin Hicks, _Optimizing Rust Struct Size: A 6-month Compiler Development Project_ (struct layout fuel bisection): https://camlorn.net/posts/April%202017/rust-struct-field-reordering/

## Overview

The unstable nightly `rustc` flag `-Z print-fuel=<crate>` reports the total optimization "fuel" consumed while compiling the named crate. It pairs directly with `-Z fuel=<crate>=<N>`, which caps the number of fuel-consuming optimization steps the compiler may perform in that crate, allowing compiler engineers and crate authors to binary-search miscompilations or unexpected optimizer regressions down to a single optimization decision.

## Mechanism & Bisection Workflow

1. **Measure baseline fuel**: Run `rustc -Z print-fuel=<crate_name> ...` (or `RUSTFLAGS="-Z print-fuel=<crate_name>" cargo build`) to print the total fuel units `F` consumed by fuel-instrumented passes (such as MIR optimizations and layout/field-reordering passes) for `<crate_name>`.
2. **Verify zero-fuel baseline**: Re-run with `-Z fuel=<crate_name>=0` to confirm whether disabling fuel-gated optimizations eliminates the suspected bug or behavioral difference.
3. **Binary search the failing step**: Bisect `N` in `[0, F]` using `-Z fuel=<crate_name>=N` until `N` passes and `N + 1` fails, pinpointing the exact optimization site without modifying source code.

## Scope & Constraints

- **Nightly-only diagnostic**: Both `-Z print-fuel` and `-Z fuel` are internal unstable flags intended for compiler debugging and regression bisection, not stable build configuration.
- **Crate-scoped accounting**: Fuel counters are scoped to the specified crate name, keeping bisection noise isolated from upstream dependencies.

## Applicability to `developing-today/code`

When investigating suspected Rust codegen or MIR-optimization regressions in `pkgs/id` crates on nightly toolchains, `-Z print-fuel=<crate>` followed by `-Z fuel=<crate>=<N>` provides a deterministic, source-preserving bisection protocol to isolate the offending transformation before filing an upstream `rust-lang/rust` issue.
