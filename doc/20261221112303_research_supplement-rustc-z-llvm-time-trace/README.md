# Research Supplement: `rustc -Z llvm-time-trace` (Chrome Trace Profiling for LLVM)

- **Track / Slice**: Track I (I646-I648)
- **Batch**: `21513-b488` (`code-producer-seat`)
- **Base Commit**: `7e2bab0bca66e0c573155eb82582f36f86a46d5c`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _`llvm_time_trace`_ ([doc.rust-lang.org/beta/unstable-book/compiler-flags/llvm-time-trace.html](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/llvm-time-trace.html)); Rust Compiler Development Guide, _Debugging LLVM_ ([rustc-dev-guide.rust-lang.org/backend/debugging.html](https://rustc-dev-guide.rust-lang.org/backend/debugging.html))

## 1. Purpose and Output Format

`-Z llvm-time-trace` is an unstable `rustc` compiler flag that directs the LLVM backend to emit a **Chrome profiler-compatible JSON file** (`llvm_timings.json`) containing structured hierarchical timings for LLVM optimization and codegen passes.

Each trace entry uses the standard Chrome Trace Event format:

- **`"ph": "X"`**: denotes a **complete event** capturing a timed span of work.
- **`tid`**: identifies the worker thread (mapping directly to parallel codegen unit execution).
- **`dur`**: records the span duration in **microseconds**, enabling interactive flamegraph and timeline inspection in `chrome://tracing` or Perfetto UI.

## 2. Choosing Between `-Z llvm-time-trace` and `-Z time-llvm-passes`

| Dimension                  | `-Z llvm-time-trace`                                                                                    | `-Z time-llvm-passes`                                                      |
| -------------------------- | ------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| **Output**                 | Structured Chrome Trace JSON file (`llvm_timings.json`).                                                | Plaintext pass summary table written to stderr.                            |
| **Concurrency visibility** | Shows per-thread timelines (`tid`), critical-path straggler codegen units, and nested pass call stacks. | Aggregates per-pass totals without interactive timeline visualization.     |
| **Log-buffer safety**      | Writes to file rather than flooding stdout/stderr build logs.                                           | Can overflow CI/Docker stderr log buffers when enabled across many crates. |

## 3. Practical Workflow in Multi-Crate Rust Workspaces

1. **Target the slow crate specifically**: Run `cargo rustc --release -p <crate> -- -Z llvm-time-trace` to inspect a single crate's LLVM bottleneck without generating trace files for every dependency.
2. **Spot straggler codegen units and inliner blowups**: Load `llvm_timings.json` into Perfetto UI to distinguish a single slow monomorphized function (e.g., `InlinerPass` dominating one `tid`) from evenly distributed LTO overhead across all threads.
