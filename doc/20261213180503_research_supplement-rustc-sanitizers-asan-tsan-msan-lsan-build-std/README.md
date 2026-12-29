# Research Supplement: `rustc` Sanitizers (`-Z sanitizer`) & `-Z build-std`

- **Batch**: `21513-b121` (`code-producer-seat`)
- **Track / Cells**: Track I (`I157`-`I159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustc`'s LLVM sanitizer instrumentation flags (`address`, `leak`, `memory`, `thread`, `cfi`, `hwaddress`), nightly `-Z build-std` requirements, and practical CI usage for `unsafe` Rust and C FFI code from [The Rust Unstable Book: `sanitizer`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Available Sanitizers & Defect Classes

Enabled via nightly `RUSTFLAGS="-Zsanitizer=<kind>"` (typically paired with an explicit `--target <triple>` so proc-macros and build scripts are not unnecessarily instrumented):

- **`address` (ASan)**: Detects stack/heap/global buffer overflows, use-after-free, use-after-return, and double-free in `unsafe` Rust and linked C/C++ FFI libraries.
- **`leak` (LSan)**: Detects unreachable leaked heap allocations at process exit (also integrated into ASan on supported Linux targets).
- **`memory` (MSan)**: Detects reads of uninitialized memory (critical for `MaybeUninit<T>` and FFI out-parameters).
- **`thread` (TSan)**: Detects data races across threads in `unsafe` concurrency primitives and FFI code.
- **Additional Hardening / Specialized Modes**: `cfi` (Control Flow Integrity), `hwaddress` (AArch64 HWASan), `dataflow`, `memtag`, `realtime`, and `shadow-call-stack`.

### 2.2 Explicit `--target` & `-Z build-std` Instrumentation

- **Why `--target` Matters**: Passing `RUSTFLAGS="-Zsanitizer=..."` without `--target` also applies sanitizer flags to host build scripts (`build.rs`) and proc-macros, which frequently breaks compilation or slows builds. Passing `--target <host-triple>` restricts `RUSTFLAGS` to target artifacts only.
- **Why `-Z build-std` Is Needed for TSan & MSan**: Precompiled `std` distributed by `rustup` is not instrumented with sanitizer metadata. Without rebuilding the standard library via `cargo +nightly test -Z build-std --target <triple>`, TSan and especially MSan can emit **false positives** (or miss synchronization inside `std::sync` primitives).

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                 | Guardrail                                                                                                      |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| False positives under MSan or TSan in `std` calls | Running `-Zsanitizer=memory` or `-Zsanitizer=thread` against uninstrumented prebuilt `std` | Pass `-Z build-std --target <triple>` on nightly when running MSan or TSan suites                              |
| Proc-macro or `build.rs` link failures under ASan | Setting `RUSTFLAGS="-Zsanitizer=address"` without `--target`                               | Always pass an explicit `--target` triple so sanitizer flags apply only to target crates, not host proc-macros |
| Uncaught UB across Rust-to-C FFI boundary         | Testing `unsafe`/FFI crates only with Miri (which cannot execute arbitrary foreign C code) | Combine Miri for pure-Rust `unsafe` with nightly ASan/TSan CI jobs for crates linking C/C++ FFI code           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`sanitizer` -- The Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | False positives under MSan or TSan in `std` calls | Running `-Zsanitizer=memory` or `-Zsanitizer=thread` against uninstrumented prebuilt `std` | Pass `-Z build-std --target <triple>` on nightly when running MSan or TSan suites |
  | Proc-macro or `build.rs` link failures under ASan | Setting `RUSTFLAGS="-Zsanitizer=address"` without `--target` | Always pass an explicit `--target` triple so sanitizer flags apply only to target crates, not host proc-macros |
  | Uncaught UB across Rust-to-C FFI boundary | Testing `unsafe`/FFI crates only with Miri (which cannot execute arbitrary foreign C code) | Combine Miri for pure-Rust `unsafe` with nightly ASan/TSan CI jobs for crates linking C/C++ FFI code |
