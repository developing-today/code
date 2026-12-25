# Research Supplement: `rustc -Z time-passes`

- **Batch**: `21513-b362` (`code-producer-seat`)
- **Track / Cells**: Track I (`I478`-`I480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _`time_passes` (`-Z time-passes`)_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/time-passes.html

## 1. Unstable Flag Semantics and Pass-Level Timing Scope (I478)

`-Z time-passes` (default: `no`) is a nightly-only internal `rustc` profiling flag (with no stabilization tracking issue) that instruments compiler phases and prints per-pass timing statistics when compiling a crate:

- **Invocation**: Pass `-Z time-passes` directly to `rustc` (or via `cargo rustc -- -Z time-passes` / `RUSTFLAGS="-Z time-passes"` on a nightly toolchain). Multiple `-Z` flags can be combined (e.g., `rustc -Z verbose-internals -Z time-passes`).
- **Compiler Phases Measured**: Emits wall-clock durations (and RSS/memory deltas where supported on the host platform) across major compiler stages, including crate parsing, macro expansion, name resolution, HIR lowering, type checking, borrow checking, MIR construction and optimization, monomorphization, LLVM IR generation/optimization, and final linking.
- **Total Line**: Concludes with a `total` summary line capturing end-to-end `rustc` execution time for that crate invocation.

## 2. Diagnostic Complementarity and Machine-Readable Output (I479)

- **Comparison with `-Z self-profile`**: `-Z time-passes` is lightweight and prints a flat/nested pass table directly to stdout without writing `.mm_profdata` event trace files, making it suited for quick regression triage and CI build logs, whereas `-Z self-profile` captures fine-grained query-level traces for flamegraph and `summarize` analysis.
- **Formatting and LLVM Granularity**:
  - `-Z time-passes-format=human` (default) prints aligned tabular rows; `-Z time-passes-format=json` emits one JSON object per pass for automated parsing in build-time dashboards.
  - Because `-Z time-passes` treats LLVM backend optimization as coarse codegen phases, pairing with `-Z time-llvm-passes` exposes individual LLVM pass timings when investigating backend bottlenecks.
- **Parallel Codegen Caveats**: Under multi-CGU parallel compilation, individual codegen-unit worker timings can exceed wall-clock elapsed time on `total`; parsers must not assume the sum of child pass durations equals `total`.

## 3. Spec-Gen Invariants and Test Targets (I480)

- **Compiler CLI & Output Invariants**:
  1. Verify invoking `rustc -Z time-passes` on a stable toolchain (without `RUSTC_BOOTSTRAP=1`) fails with the standard unstable `-Z` option error rather than silently ignoring the flag.
  2. Verify invoking `rustc -Z time-passes` on nightly emits pass timing rows culminating in a `total` entry without altering the compiled artifact bytes or exit status.
  3. Verify `rustc -Z time-passes -Z time-passes-format=json` emits valid line-delimited JSON objects with pass name and timing fields that parse cleanly in CI telemetry pipelines.
  4. Verify build-time parsers tolerate overlapping parallel codegen timings where the sum of individual pass rows exceeds `total`.
- **Primary Source**: The Rust Unstable Book, *`time_passes` (`-Z time-passes`)* -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/time-passes.html
