# `Miri` (`-Zmiri-tree-borrows`) & `BorrowSanitizer` CI Gate for Rust/Zig FFI

- **Status**: `r2` (Promoted Deep Research)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Parent Epic**: `Refs #20785`
- **Primary Citations**:
  - [Rust `miri` Repository & CLI Flag Reference (`rust-lang/miri`)](https://github.com/rust-lang/miri)
  - [Rust Internals — `[Pre-RFC] Emit Retags in Codegen` (`BorrowSanitizer` / `icmccorm` & `RalfJung`, Nov–Dec 2025)](https://internals.rust-lang.org/t/pre-rfc-emit-retags-in-codegen/23706)
  - [BorrowSanitizer Paper (`arXiv:2612.19480v1`, Dec 11, 2026)](https://arxiv.org/html/2612.19480v1)
  - [Undefined Behavior Across Foreign Function Boundaries (ICSE 2025 / `MiriLLI`)](https://www.computer.org/csdl/proceedings-article/icse/2025/056900a704/251mGWkQmIw)
- **Related**:
  - [`Miri`, `Tree Borrows`, and `BorrowSanitizer` (`BSan`, 2025–2026) Deep Dive](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
  - [Rust/Zig `cdylib` FFI & UniFFI ABI Boundaries](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)

## 1. Executive Summary & CI Gate Objective

Undefined Behavior (UB) at Rust ↔ C/Zig/Roc FFI boundaries is uniquely dangerous because Rust's compiler emits LLVM `noalias` metadata based on Rust's aliasing model, while foreign code operates outside Rust's borrow checker. As documented in the `BorrowSanitizer` Pre-RFC on Rust Internals, even the Rust-maintained `flate2-rs` crate suffered a real aliasing UB bug when passing `&mut *state` across FFI to `mz_deflateInit2`, which saved a copy of the pointer that Rust later invalidated by mutating `*state` through a different `&mut` ([Pre-RFC: Emit Retags in Codegen](https://internals.rust-lang.org/t/pre-rfc-emit-retags-in-codegen/23706)).

Because **Miri** cannot inspect memory accesses inside compiled foreign C/Zig code and **`BorrowSanitizer` (`BSan`)** is not yet an upstream stable `rustc -Zsanitizer=` flag, `developing-today/code` needs a **tiered CI UB-detection gate**:

1. **Tier 1 (Immediate Nightly PR/Scheduled Gate — Pure-Rust & FFI Marshaling)**: `cargo +nightly miri test` with `-Zmiri-tree-borrows -Zmiri-strict-provenance` on isolated unit tests for `unsafe` data structures, custom allocators, and C-ABI struct marshaling (mocking OS/network syscalls).
2. **Tier 2 (Immediate Native FFI Integration Gate — Cross-Language Memory Safety)**: Compile C/Zig + Rust FFI integration suites with **ASan + UBSan** (`-Zsanitizer=address` + Zig `Debug`/`ReleaseSafe` safety checks) to catch out-of-bounds, use-after-free, alignment, and uninitialized-memory faults across the actual foreign boundary.
3. **Tier 3 (Tracked 2027 Upgrade — `BorrowSanitizer` / Codegen Retag Instrumentation)**: Track upstream `rustc` MCP/codegen retag lowering (`__retag` / MIR assignment & call-terminator retags) to add native cross-language Tree Borrows checking once `BSan` ships in nightly toolchains.

## 2. Miri Flag Engineering & `BorrowSanitizer` Architecture

### 2.1 Recommended `MIRIFLAGS` for `developing-today/code`

Per the [`rust-lang/miri` reference](https://github.com/rust-lang/miri), exact flag selection controls both bug-finding precision and CI wall-clock budget:

- **`-Zmiri-tree-borrows`**: Enables the Tree Borrows aliasing model (lazy `Reserved` → `Unique` activation on first write, function-entry protectors, sibling-offset tolerance). Note `rust-lang/miri` explicitly warns that Tree Borrows is **more permissive than Stacked Borrows**, so code accepted under Tree Borrows today could still be rejected by a stricter future specification; running a periodic Stacked Borrows check on core `unsafe` primitives remains valuable.
- **`-Zmiri-strict-provenance`**: Halts execution on any integer-to-pointer cast (`ptr::with_exposed_provenance` / `as *const T`) where pointer provenance cannot be tracked—catching provenance-erasing FFI handle patterns immediately.
- **`-Zmiri-tree-borrows-implicit-writes`**: Opt-in stricter mode that models implicit writes on all `&mut` function arguments (useful for hardening core `id`/`fleet` FFI wrappers).
- **Determinism & Leak/Concurrency Controls**: Keep isolation enabled by default (deterministic seed `0`; vary `-Zmiri-seed=<N>` in nightly fuzzing), keep data-race detection enabled (do **not** set `-Zmiri-disable-data-race-detector`), and tune `-Zmiri-provenance-gc=20000` / `-Zmiri-provenance-gc-min-size=64` (defaults) only if long-running tests hit memory ceilings. Use `-Zmiri-disable-isolation` strictly for local debugging with `RUST_BACKTRACE=1`.

### 2.2 How `BorrowSanitizer` (`BSan`) Closes Miri's FFI Blind Spot

In standard `rustc`, MIR `Retag` statements (like `Retag([fn entry] _1)` for function-entry protectors) are discarded before LLVM codegen, leaving native sanitizers blind to Rust's aliasing rules ([Pre-RFC: Emit Retags in Codegen](https://internals.rust-lang.org/t/pre-rfc-emit-retags-in-codegen/23706)).

`BorrowSanitizer` bridges this by lowering retag semantics into LLVM IR instrumentation calls carrying five pieces of metadata: target pointer, pointee byte size, serialized permission kind (`retag_perm`), function-entry protector flag, and a constant offset/size table of `UnsafeCell` interior-mutable fields. In late-2025 compiler design discussions (`icmccorm`, `RalfJung`, `CAD97`), consensus converged on a **single `__retag` intrinsic** emitted during MIR-to-LLVM codegen (at MIR assignments and function-call terminators) rather than relying on explicit MIR `Retag` statements or LLVM `!captures` metadata (which conveys less information than Tree Borrows).

## 3. Safe `MaybeUninit` Out-Parameter Contract at Rust ↔ Zig / Roc Boundaries

To satisfy both **Tree Borrows + Strict Provenance** (Tier 1 Miri) and **foreign C/Zig ABI** rules (Tier 2 ASan/Zig `ReleaseSafe`):

1. **Never Pass `&mut T` Across FFI When Foreign Code Retains or Partially Initializes Memory**: Pass raw `*mut MaybeUninit<T>` (or `*mut u8` + explicit `len: usize`) derived via `&raw mut` / `MaybeUninit::as_mut_ptr()`, avoiding function-entry `&mut` protectors that foreign pointer retention (the `flate2-rs` failure mode) would invalidate.
2. **Initialize Every Padding & Field Byte Before `assume_init()`**: C/Zig structs may leave padding bytes indeterminate. For FFI out-parameters, either zero-initialize with `MaybeUninit::<T>::zeroed()` before passing the raw pointer to Zig/C, or copy fields individually via `ptr::read` / explicit field-by-field deserialization rather than calling `assume_init()` on a partially populated `#[repr(C)]` struct.
3. **Preserve Provenance Across Opaque Handles**: Never round-trip Rust pointers through `usize`/`u64` integer handles in Zig or Roc host callbacks; use `NonNull<c_void>` / `*mut c_void` opaque pointers (or an explicit slab/generational index table) so `-Zmiri-strict-provenance` passes cleanly.
4. **Separate Pure Marshaling Tests From Syscall/Foreign Calls**: Structure every FFI crate with a `#[cfg(test)]` pure-Rust ABI round-trip module (testing layout, alignment, `MaybeUninit` wrappers, and slice-to-raw-parts invariants) that runs under Miri in seconds without needing `libffi` or OS mocks.

## 4. Comparative Matrix: UB Detection Tools for Rust/Zig/Roc CI

| Tool                                                        | Scope                                           | Aliasing Model                                                    | Crosses Rust↔C/Zig FFI?                                              | Typical CI Cost                                   | Current Status (Dec 2026)                                     |
| :---------------------------------------------------------- | :---------------------------------------------- | :---------------------------------------------------------------- | :------------------------------------------------------------------- | :------------------------------------------------ | :------------------------------------------------------------ |
| **`Miri` (`-Zmiri-tree-borrows -Zmiri-strict-provenance`)** | Pure-Rust `unsafe` + FFI marshaling unit tests  | Tree Borrows + Strict Provenance                                  | No (blind inside foreign `.so`/`.a`; limited `libffi`)               | `10×`–`100×` native (fast on filtered unit tests) | Production nightly (`rustup component add miri`)              |
| **ASan + UBSan + Zig `ReleaseSafe`**                        | Full Rust + C + Zig integration tests           | Memory bounds, UAF, alignment, integer/null UB (no Rust aliasing) | **Yes** (native compiled binaries)                                   | `1.5×`–`3×` native                                | Production today                                              |
| **`BorrowSanitizer` (`BSan`)**                              | Native Rust + C/C++/Zig multi-language binaries | Tree Borrows via LLVM `__retag` instrumentation                   | **Yes** (detects foreign writes invalidating protected Rust borrows) | Native-speed instrumentation (research prototype) | Research (`arXiv:2612.19480v1`); upstream `rustc` MCP pending |

## 5. Cross-Platform, WebAssembly & Android Implications

- **Cross-Target Testing Inside Miri**: Miri can interpret code targeting foreign architectures (`cargo +nightly miri test --target aarch64-linux-android` or `--target wasm32-unknown-unknown` for pure-Rust logic) on an x86-64 Linux CI runner—catching endianness, pointer-width (`32-bit` Wasm vs. `64-bit` Linux/Android), and alignment UB without needing Android emulators or Wasm runtimes.
- **WebAssembly (`id` / Roc Wasm Hosts)**: Strict provenance (`-Zmiri-strict-provenance`) and `32-bit` `usize` testing under Miri catch pointer-truncation and linear-memory aliasing bugs before compiling to `wasm32`.
- **Android (`cargo-ndk` / UniFFI)**: Run Tier 1 Miri on pure-Rust UniFFI/JNI marshaling crates and Tier 2 ASan/HWASan on Android instrumentation tests for `arm64-v8a` native libraries.

## 6. Evidence Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts (Primary Docs)**:
  - `rust-lang/miri` documents `-Zmiri-tree-borrows`, `-Zmiri-strict-provenance`, `-Zmiri-tree-borrows-implicit-writes`, `-Zmiri-disable-isolation`, `-Zmiri-provenance-gc` (`20000`), `-Zmiri-provenance-gc-min-size` (`64`), `-Zmiri-num-cpus` (`1`), and warns that Tree Borrows is more permissive than Stacked Borrows ([`rust-lang/miri`](https://github.com/rust-lang/miri)).
  - The `flate2-rs` / `mz_deflateInit2` FFI aliasing bug and the LLVM `__retag` codegen lowering design (`icmccorm`, `RalfJung`, `CAD97`) are documented in the [Rust Internals Pre-RFC](https://internals.rust-lang.org/t/pre-rfc-emit-retags-in-codegen/23706).
  - `BorrowSanitizer` (`arXiv:2612.19480v1`, Dec 11, 2026) and `MiriLLI` (ICSE 2025) are documented in peer-reviewed/preprint literature cited in the parent deep dive.
- **Vendor / Maintainer Claims**:
  - `BorrowSanitizer` authors target upstream `rustc` compiler integration via MCP/Project Goal; RalfJung noted that emitting retags directly during codegen on MIR assignments and call terminators is the most future-proof path.
- **Speculation / Open Engineering Hypotheses**:
  - Exact CI wall-clock overhead for `developing-today/code` depends on which workspace crates contain `unsafe` blocks and isolate OS syscalls; the initial CI job should start with a curated crate allowlist (`--package`) capped at a 5-minute timeout and expand iteratively.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Gate any `unsafe` serialization, crypto, or FFI marshaling modules in `id` with nightly `cargo miri test -Zmiri-tree-borrows -Zmiri-strict-provenance` (including `--target wasm32-unknown-unknown` for browser/worker targets).
- **Roc**: Enforce the `MaybeUninit` + raw-pointer (`*mut c_void`) out-parameter contract across all Rust ↔ Roc host ABI shims and Zig FFI bridges so foreign memory retention cannot trigger LLVM `noalias` miscompilation.
- **Launchpad**: Keep Launchpad's `cdylib`/UniFFI native bridges covered by both Tier 1 Miri (marshaling unit tests) and Tier 2 ASan/UBSan + Zig `ReleaseSafe` integration suites before cutting releases.
- **Super**: Run nightly multi-seed Miri (`-Zmiri-seed=...`) on long-lived Super daemon `unsafe` primitives (lock-free queues, ring buffers, terminal/VT bindings) to catch subtle concurrency and provenance UB.
- **Fleet**: Add a dedicated, non-blocking-at-first nightly Miri CI workflow on Fleet runners targeting an explicit list of `unsafe`/FFI crates, promoting it to a required PR check once test runtime is verified under 3–5 minutes.
