# `rustc` Unstable Flag `-Z sanitizer-memory-track-origins`

- **Batch**: `21513-b531` (`offset-producer-seat`, Track I, cells `I703-I705`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book -- `sanitizer-memory-track-origins`, `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer-memory-track-origins.html`

## 1. Overview and Purpose

`-Z sanitizer-memory-track-origins` is an unstable nightly `rustc` compiler flag that controls origin tracking when compiling with LLVM MemorySanitizer (`-Z sanitizer=memory`). MemorySanitizer detects reads of uninitialized memory (common across `unsafe` Rust, `MaybeUninit`, and C/C++ FFI boundaries), while origin tracking records _where_ the uninitialized value was originally allocated and optionally how it propagated through stores before triggering a diagnostic.

Without origin tracking, MSan reports only the sink site where uninitialized memory is branched on or passed to a syscall; with origin tracking enabled, MSan attaches allocation stack traces (and store chains at level 2), substantially reducing root-cause triage time.

## 2. Flag Syntax and Tracking Levels

The flag accepts an optional integer level (`=0`, `=1`, or `=2`), or may be passed bare (`-Z sanitizer-memory-track-origins`, equivalent to `=2` in LLVM/rustc defaults; consult target toolchain version when pinning CI):

| Value | Behavior                                                                                  | Typical Overhead (vs. Uninstrumented) | Best Use Case                                                                   |
| ----- | ----------------------------------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------- |
| `0`   | Origin tracking disabled; only shadow bits are maintained.                                | ~2x-3x CPU, ~2x RAM                   | High-throughput fuzzing where crash repros are re-run with origins enabled.     |
| `1`   | Tracks the original allocation site (stack or heap) of each uninitialized value.          | ~3x-4x CPU, ~3x RAM                   | Balanced CI sanitizer runs needing allocation site diagnostics.                 |
| `2`   | Tracks original allocation site plus intermediate store chain (up to LLVM's chain limit). | ~4x-5x+ CPU, ~3x RAM                  | Deep debugging of FFI structs, ring buffers, and multi-hop `MaybeUninit` flows. |

## 3. Required Companion Flags and Build Hygiene

Because MSan maintains per-byte shadow memory across the entire address space, **all** linked code -- including Rust's `std`, `core`, `alloc`, and any C/C++ static libraries -- must be instrumented with MSan to avoid false positives:

```sh
RUSTFLAGS="-Z sanitizer=memory -Z sanitizer-memory-track-origins=2" \
RUSTDOCFLAGS="-Z sanitizer=memory -Z sanitizer-memory-track-origins=2" \
cargo +nightly test -Z build-std --target x86_64-unknown-linux-gnu
```

### Critical Constraints

1. **Nightly Toolchain Required**: Both `-Z sanitizer=memory` and `-Z sanitizer-memory-track-origins` require a nightly `rustc` and `rust-src` component (`rustup component add rust-src --toolchain nightly`) for `-Z build-std`.
2. **Target Support**: MSan is primarily supported on 64-bit Linux targets (such as `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`) due to fixed virtual address space shadow mapping requirements.
3. **FFI Instrumentation Consistency**: Uninstrumented C dependencies compiled via `cc` or `bindgen` will leave shadow memory marked as uninitialized when writing to output buffers, causing spurious MSan failures unless compiled with Clang `-fsanitize=memory -fsanitize-memory-track-origins=2`.
4. **Incompatibility with Other Sanitizers**: MemorySanitizer cannot be combined in the same binary with AddressSanitizer (`address`), ThreadSanitizer (`thread`), or LeakSanitizer (`leak`).

## 4. CI Integration Pattern

A practical two-tier workflow keeps sanitizer runtime bounded while preserving diagnostic fidelity:

1. **Fast Gate (`=0` or `=1`)**: Run unit and property tests under `-Z sanitizer=memory -Z sanitizer-memory-track-origins=1` on Linux nightly runners to catch uninitialized reads in `unsafe` modules and FFI wrappers.
2. **Triage Replay (`=2`)**: On failure (or nightly scheduled deep runs), re-execute the failing test filter with `-Z sanitizer-memory-track-origins=2` and `MSAN_OPTIONS=print_stats=1:halt_on_error=1` to capture the full store-propagation chain.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify the Rust Unstable Book URL (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer-memory-track-origins.html`), and confirm flag names match current nightly `rustc -Z help`.
