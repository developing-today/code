# Research Supplement: `rustc -Z time-llvm-passes` (LLVM Backend Pass Timing)

- **Track / Slice**: Track I (I643-I645)
- **Batch**: `21513-b486` (`code-producer-seat`)
- **Base Commit**: `f1977ef7309efbfa260c06e9e9e374df3dbc81aa`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _`time_llvm_passes`_ ([doc.rust-lang.org/beta/unstable-book/compiler-flags/time-llvm-passes.html](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/time-llvm-passes.html)); Rust Compiler Development Guide, _Debugging LLVM_ ([rustc-dev-guide.rust-lang.org/backend/debugging.html](https://rustc-dev-guide.rust-lang.org/backend/debugging.html))

## 1. Purpose and Stability Status

`-Z time-llvm-passes` is an **internal unstable** `rustc` flag (with no stabilization tracking issue, intended primarily for compiler debugging and backend compile-time investigation) that instructs the LLVM codegen backend to measure and print the execution time of **each LLVM optimization and codegen pass**.

When a Rust crate exhibits slow release builds or LTO regressions where `cargo build --timings` shows a single crate dominating wall-clock time, `-Z time-llvm-passes` breaks down where LLVM spends time inside that crate's optimization pipeline (for example, `InlinerPass`, instruction combining, or register allocation).

## 2. Comparison with Companion `rustc` Profiling Flags

| Flag                      | Output Format                                                                                                     | Best Use Case                                                                                                      |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **`-Z time-llvm-passes`** | Plaintext summary table of per-pass LLVM timings printed to stderr.                                               | Quick terminal/log inspection to spot dominant LLVM optimization or machine-codegen passes on a single crate.      |
| **`-Z llvm-time-trace`**  | Chrome tracing JSON (`llvm_timings.json`) recording `"ph": "X"` complete events with `tid` and microsecond `dur`. | Flamegraph / timeline visualization across threads and codegen units when plaintext tables are too noisy or large. |
| **`-Z verify-llvm-ir`**   | Diagnostic errors if LLVM IR verification fails.                                                                  | Complementary correctness check (not timing) when debugging miscompilations or custom LLVM pass configurations.    |

## 3. Practical Profiling Caveats

1. **Log volume in multi-crate workspaces**: Passing `RUSTFLAGS="-Z time-llvm-passes"` globally across a large Cargo build emits a full plaintext timing report for every crate and codegen unit, which can easily exceed CI or container log buffers (e.g., 2 MiB Docker build log limits). Scope it to a single target crate using `cargo rustc --release -p <crate> -- -Z time-llvm-passes`.
2. **Nightly-only / internal surface**: Because `time-llvm-passes` has no tracking issue, its output layout and availability follow upstream `rustc`/LLVM internals; keep it strictly in ad-hoc profiling commands or diagnostic CI lanes rather than default build flags.
3. **Pair with `-C codegen-units=1` for deterministic pass attribution**: Reducing parallelism during a targeted measurement makes per-pass totals easier to compare before and after refactoring generic/monomorphized hot paths.
