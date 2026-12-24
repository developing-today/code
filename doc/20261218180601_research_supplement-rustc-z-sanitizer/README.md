# Research Supplement: `rustc` Unstable Flag `-Z sanitizer`

- **Batch**: `21513-b358` (`code-producer-seat`)
- **Track / Cells**: Track I (`I472`-`I474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book, _sanitizer_ -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html

## 1. Supported Sanitizer Modes and Fault Classes (I472)

The unstable `rustc` flag `-Z sanitizer=<name>` enables LLVM compile-time instrumentation and links the corresponding sanitizer runtime to catch memory safety, concurrency, and control-flow errors in `unsafe` Rust and FFI boundaries:

- **`address` (ASan)**: Detects heap/stack/global buffer out-of-bounds, use-after-free, use-after-return, and double-free bugs via shadow memory and redzones (also enables leak detection by default on Linux).
- **`leak` (LSan)**: Standalone run-time memory leak detector with minimal execution overhead (does not require shadow-memory instrumentation).
- **`memory` (MSan)**: Detects reads of uninitialized memory; requires **all** linked code -- including the Rust standard library (`-Z build-std`) and C dependencies -- to be instrumented with MSan to avoid false positives.
- **`thread` (TSan)**: Detects data races on unsynchronized shared memory accesses across threads (requires `-Z build-std` so `std::sync` primitives are properly instrumented).
- **`hwaddress` (HWASan)** / **`memtag`**: Hardware-assisted tagging sanitizers on AArch64 (Top Byte Ignore / MTE) with substantially lower memory overhead than ASan.
- **`cfi` / `kcfi`**: Control Flow Integrity checks on indirect function calls (requires `-C lto` for `cfi`; `kcfi` supports kernel/no-LTO builds).

## 2. Build Constraints, Target Requirements, and Mutual Exclusivity (I473)

- **Explicit `--target` Flag**: Running sanitizers under Cargo generally requires passing `--target <triple>` explicitly so sanitizer flags apply only to target binaries and NOT to build scripts (`build.rs`) or proc-macros.
- **Standard Library Instrumentation (`-Z build-std`)**: `memory` and `thread` sanitizers require rebuilding `std` from source (`cargo +nightly test -Z build-std --target x86_64-unknown-linux-gnu`) with `RUSTFLAGS=-Zsanitizer=thread` (or `memory`); without instrumented `std`, TSan misses happens-before edges in `Mutex`/`Arc` and MSan reports false-positive uninitialized reads.
- **Incompatible Combinations**: `address`, `memory`, and `thread` sanitizers are mutually exclusive in a single binary because they claim overlapping virtual address shadow regions; `-Z sanitizer=cfi` additionally requires LTO (`-C lto`).

## 3. Validation and Spec-Gen Invariants (I474)

- **Target Support Matrix**: Sanitizer availability is target-dependent (e.g., `x86_64-unknown-linux-gnu` supports `address`, `leak`, `memory`, `thread`, `cfi`; `aarch64-unknown-linux-gnu` adds `hwaddress`; Windows MSVC has limited support).
- **Compiler & Runtime Test Targets**:
  1. Verify an intentional `unsafe` heap out-of-bounds read triggers an `AddressSanitizer: heap-buffer-overflow` abort when compiled with `-Z sanitizer=address`.
  2. Verify passing incompatible sanitizers (`-Z sanitizer=address -Z sanitizer=thread`) fails at `rustc` CLI validation with a clear conflict diagnostic.
  3. Verify `-Z sanitizer=cfi` without `-C lto` fails compilation cleanly rather than silently omitting CFI checks.
  4. Verify an unrecognized sanitizer name (`-Z sanitizer=bogus`) exits non-zero with valid option diagnostics.
