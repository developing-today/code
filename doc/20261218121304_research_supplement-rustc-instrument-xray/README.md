# Research Supplement: `rustc` LLVM XRay Instrumentation (`-Z instrument-xray`)

- **Batch**: `21513-b346` (`code-producer-seat`)
- **Track / Cells**: Track I (`I457`-`I459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _`instrument-xray`_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/instrument-xray.html

## 1. Mechanism and Zero-Overhead Runtime Patching (I457)

`-Z instrument-xray` enables LLVM's XRay function-call tracing instrumentation during `rustc` codegen. Unlike sampling profilers (`perf`) or always-on tracing hooks, XRay inserts tiny, nop-padded **instrumentation sleds** at function entry and exit points and records their locations in an ELF `xray_instr_map` section:

- **Disabled at Runtime (Default)**: Sleds execute as a single jump/nop sequence, imposing near-zero overhead so binaries can be deployed with XRay compiled in.
- **Enabled at Runtime**: Setting `XRAY_OPTIONS="patch_premain=true xray_mode=xray-basic"` (or `xray-fdr` for Flight Data Recorder ring-buffer mode) instructs the linked XRay runtime library to patch sleds in memory into calls to the XRay trampoline, recording nanosecond-resolution function entry/exit events without recompiling.
- **Post-Processing**: Trace logs (`xray-log.<bin>.*`) are inspected with `llvm-xray account`, `llvm-xray stack`, `llvm-xray graph`, or converted to Chrome Trace Event format via `llvm-xray convert`.

## 2. Sub-Options and Threshold Semantics (I458)

`-Z instrument-xray` accepts either a bare boolean (`-Z instrument-xray` / `-Z instrument-xray=yes`) or a comma-separated list of key-value/flag options:

- **`always`**: Instrument every function regardless of instruction count or loop structure (overrides `instruction-threshold` and `ignore-loops`).
- **`never`**: Disable XRay instrumentation for all functions in this crate (overrides `always`; useful when passing per-crate flags via `RUSTFLAGS` vs. `cargo rustc`).
- **`ignore-loops`**: Do not automatically instrument functions solely because they contain loops (by default, LLVM XRay instruments functions with loops even if below the instruction threshold).
- **`instruction-threshold=N`**: Minimum number of LLVM IR instructions a function must contain to receive XRay sleds (default is `200`). Lowering `N` captures smaller leaf functions at higher binary-size and trace-volume cost.
- **`skip-entry`**: Omit entry sleds (only instrument function exits).
- **`skip-exit`**: Omit exit sleds (only instrument function entries; useful for call-count or flame-entry profiling without latency pairing).

Combining mutually contradictory flags (`always` and `never` in the same `-Z instrument-xray=...` invocation) is rejected by `rustc` flag validation.

## 3. Platform Constraints, Linker Interaction, and Spec-Gen Invariants (I459)

- **Target Support**: LLVM XRay runtime support is platform-specific (primarily Linux `x86_64`, `aarch64`, `arm`, `powerpc64le`, and selected BSD/Fuchsia targets); invoking `-Z instrument-xray` on an unsupported target fails at compile or link time.
- **Inlining Interaction**: XRay sleds are emitted during LLVM machine-function lowering **after** inlining. Functions inlined into callers will not appear as separate XRay events unless marked `#[inline(never)]` or compiled at lower optimization levels.
- **Nightly-Only Flag**: Because `-Z instrument-xray` is an unstable `-Z` flag, it requires a nightly `rustc` toolchain (or `RUSTC_BOOTSTRAP=1` in controlled builds).
- **CLI & Codegen Test Targets**:
  1. Verify `-Z instrument-xray=always,never` fails option validation with a diagnostic error.
  2. Verify `-Z instrument-xray=instruction-threshold=50,ignore-loops` parses and sets the LLVM `function-instrument=xray-always` / threshold attributes appropriately.
  3. Verify `-Z instrument-xray=skip-entry` and `-Z instrument-xray=skip-exit` independently suppress entry vs. exit sled attributes.
  4. Verify compiled ELF artifacts on supported Linux targets contain an `xray_instr_map` section when instrumentation is enabled.
- **Primary Source**: The Rust Unstable Book, _`instrument-xray`_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/instrument-xray.html
