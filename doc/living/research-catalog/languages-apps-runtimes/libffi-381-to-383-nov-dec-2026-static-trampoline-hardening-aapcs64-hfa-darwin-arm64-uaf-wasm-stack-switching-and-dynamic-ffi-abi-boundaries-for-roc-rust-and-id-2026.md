# `libffi` 3.8.1–3.8.3 (Nov–Dec 2026): Static Trampoline W^X Hardening, AAPCS64 HFA/HVA, Darwin arm64 UAF, Wasm Stack Switching, and Dynamic FFI ABI Boundaries for Roc, Rust, and `id`

**Status:** Living Research Entry (Last verified: December 2026)
**Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3`)
**Related Issues:** `#20785`
**Scope:** `libffi` (`v3.5.2`–`v3.8.3`, August 2025 – December 4, 2026) architecture, reusable call plans (`ffi_call_plan_*`), `FFI_TYPE_VECTOR` SIMD ABI support, static-trampoline & dual-mapped W^X closure hardening (removing silent `RWX` fallback), the November–December 2026 multi-architecture security advisory wave (`GHSA-*`), Wasm/Emscripten `>=2 GiB` heap & stack-switching fixes, and concrete implications for `Roc`, `Rust`, `Zig`, `Android`, and `id` dynamic-linking / plugin ABI boundaries.

## 1. Executive Summary

[`libffi`](https://github.com/libffi/libffi) (`libffi.so.8`) is the foundational C library that constructs foreign function call frames (`ffi_call`) and runtime callable closures (`ffi_closure_alloc`) dynamically across CPU architectures and calling conventions when function signatures are not known at compile time—underpinning Python `ctypes`/`cffi`, Ruby `ffi`, GHC, Guile, OpenJDK JNA, and dynamic host-to-plugin bridges.

Between **June and December 2026**, `libffi` underwent its most consequential architectural and security hardening cycle in years ([`libffi` GitHub Releases](https://github.com/libffi/libffi/releases)):

1. **New Runtime Primitives (`v3.6.0`–`v3.8.0`, Jun–Aug 2026):** Added AArch64 Guarded Control Stack (GCS), **reusable call plans** (`ffi_call_plan_alloc` / `ffi_call_plan_invoke` / `ffi_call_plan_free` + `ffi_call_plan_size`), **`FFI_TYPE_VECTOR` SIMD** layout support on AArch64 and x86-64, and cached page-size fallback verdicts for 64 KB-page AArch64 hosts.
2. **Massive Multi-Target Security & ABI Conformance Wave (`v3.8.1`–`v3.8.3`, Nov 14 – Dec 4, 2026):** Resolved dozens of local high-complexity memory-corruption, information-leak, and W^X-bypass advisories while preserving `libffi.so.8` ABI compatibility. Most critically, **`v3.8.3` eliminated silent `RWX` fallback** in `ffi_closure_alloc` (failing closed under FD/memory shortage instead of mapping writable-and-executable memory), capped nested struct depth at `256`, stopped leaking stale stack bytes into struct results (`GHSA-vw6q-85pv-vhgp`), and patched AArch64 AAPCS64 HFA/HVA offsets, Darwin arm64 `>1024` closure UAF, Linux static-trampoline `/proc/self/maps` truncation & fork immutability, and Wasm `>=2 GiB` heap + stack-switching bugs.

For `developing-today/code` (`Roc`, `id`, `Fleet`, `Launchpad`), `libffi`'s 2026 advisory wave reinforces a core architectural rule: **prefer static, compile-time-checked C ABI boundaries (`Diplomat`, `UniFFI`, or Roc host glue) over runtime `libffi` marshalling and dynamic closures** wherever signatures are known ahead of time—and whenever transitive runtimes (Python, Ruby, Nix build tools) depend on `libffi`, pin **`>= 3.8.3`** to eliminate silent `RWX` fallback and Apple Silicon/AArch64 closure corruption.

## 2. Architecture: Call Interfaces (`ffi_cif`), Call Plans, and Static Trampolines

`libffi` solves two distinct runtime ABI problems:

1. **Dynamic Outbound Calls (`ffi_prep_cif` + `ffi_call`):** Given runtime descriptors of argument types (`ffi_type` scalars, structs, unions, complex numbers, or `FFI_TYPE_VECTOR` SIMD types), `ffi_prep_cif` computes target-specific register assignments and stack layout according to the host ABI (System V AMD64, Win64, AAPCS64, Darwin arm64, RISC-V, Wasm). In **`v3.7.0` (Jul 8, 2026)**, `libffi` added **reusable call plans** (`ffi_call_plan_alloc`, `ffi_call_plan_invoke`, `ffi_call_plan_free`) plus `ffi_call_plan_size` in **`v3.8.0` (Aug 8, 2026)** so embedders can pre-compile repeated call shapes and account for long-lived plan memory ([`libffi` Releases](https://github.com/libffi/libffi/releases)).
2. **Dynamic Inbound Closures (`ffi_closure_alloc` + `ffi_prep_closure_loc`):** Translates a C function pointer callback back into a language runtime handler with bound user data. Historically, this required JIT-writing machine code into `RWX` memory—violating modern W^X policies on Android, iOS, macOS Hardened Runtime, and SELinux. `libffi` addresses this via two mechanisms:
   - **Dual-Mapped Allocators:** Maps the same backing memory twice (one `RW` mapping for writing closure data, one `RX` mapping for execution).
   - **Static Trampolines:** Pre-compiles a page-aligned table of read-only executable trampoline stubs inside `libffi`'s own `.text` segment and maps a sibling data page at a fixed page offset from the code table, allowing each stub to load its closure context via PC-relative addressing without ever generating new executable code at runtime.

## 3. Release Evolution (`v3.5.2` → `v3.8.3`, Aug 2025 – Dec 2026)

| Release                | Date           | Headline Capabilities & Hardening ([`libffi` GitHub Releases](https://github.com/libffi/libffi/releases))                                                                                                                                                                                                           |
| :--------------------- | :------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v3.5.2`**           | Aug 2, 2025    | Emscripten `wasm64` target (`#927`); close trampoline file descriptors on `exec`.                                                                                                                                                                                                                                   |
| **`v3.6.0`**           | Jun 20, 2026   | AArch64 **GCS (Guarded Control Stack)**; RISC-V static trampolines; LoongArch32; conditional `__int128`; x86-64 IEEE `binary128` `long double` (e.g., x86_64 Android); bundled `dlmalloc` updated to `2.8.6` (TSan `#873` & `sys_trim` fixes).                                                                      |
| **`v3.7.0` / `3.7.1`** | Jul 8–10, 2026 | **Reusable call plans** (`ffi_call_plan_*`); `NULL` `rvalue` discard; Windows ARM64 (MSVC) CI; Darwin AArch64 `int128` `x7`/stack split fix (`#993`); AArch64 large-struct corruption fix.                                                                                                                          |
| **`v3.8.0`**           | Aug 8, 2026    | **`FFI_TYPE_VECTOR` (SIMD)** for AArch64 & x86-64 (`#1000`); `ffi_call_plan_size`; cached static-trampoline "unsupported" verdict on large-page hosts (e.g. 64 KB AArch64); PowerPC64 ELFv2 `_Complex long double`.                                                                                                 |
| **`v3.8.1`**           | Nov 14, 2026   | ABI-compatible (`libffi.so.8`) security release: AArch64 AAPCS64 HFA/HVA & `>16B` struct offset, Darwin arm64 `>1024` closures UAF, Linux `/proc/self/maps` truncation, x86-64 System V undefined vector rejection (`FFI_BAD_TYPEDEF`), Wasm `>=2 GiB` heap & stack switching, `static` bundled `dlmalloc` symbols. |
| **`v3.8.2`**           | Nov 25, 2026   | Static-trampoline temp code-table made immutable across `fork()` (`GHSA-7qx4-vhpx-x6qm`); oversized signatures rejected; over-aligned by-value aggregates fixed across 6 architectures; x86-64 Win64 vector rejection on non-Windows builds.                                                                        |
| **`v3.8.3`**           | Dec 4, 2026    | **Fail-closed W^X** (no `RWX` fallback in `ffi_closure_alloc`); nested struct depth capped at `256`; stale stack-byte leak fix (`GHSA-vw6q-85pv-vhgp`); AArch64 PAC + Go closures; dynamic-loader fallback when `/proc/self/maps` is unusable (`#1084`); Wasm variadic & padded union fixes.                        |

## 4. Deep Dive: The Nov–Dec 2026 Security & ABI Failure Modes

The `v3.8.1`–`v3.8.3` advisories expose five systemic failure classes inherent to dynamic C ABI marshalling ([`libffi` Releases](https://github.com/libffi/libffi/releases)):

1. **Silent W^X Degradation & Fork/Exec Trampoline Hijacking (`v3.8.1`–`v3.8.3`):**
   - Prior to `v3.8.3`, when file descriptors or memory ran tight, `ffi_closure_alloc` could silently fall back to `RWX` mappings (`GHSA-26w4-x7cp-hqrf` et al.). `v3.8.3` enforces fail-closed allocation instead.
   - On Linux/Cygwin, static-trampoline initialization parsed `/proc/self/maps`, truncating paths at the first space without verifying the reopened file (`GHSA-fq46-69xf-x5gf`). `v3.8.2` made the temporary code-table file immutable so a forked child cannot overwrite its parent's closures (`GHSA-7qx4-vhpx-x6qm`), and `v3.8.3` falls back to the dynamic loader when `/proc/self/maps` is unusable (`#1084`).
2. **AArch64 AAPCS64 & Darwin arm64 Scale Bugs (`v3.8.1`–`v3.8.3`):**
   - On AArch64, `ffi_call` placed pointers to by-value composites larger than 16 bytes at the wrong stack offset and misdetected Homogeneous Floating-point/Vector Aggregates (HFA/HVA) (`GHSA-h52h-3759-xqm4`, `GHSA-vg77-j273-647r`), while `v3.8.3` also fixed Pointer Authentication (PAC) with Go closures and VFP stack overflow.
   - On macOS Apple Silicon (Darwin arm64), exceeding a single trampoline table (**over `1,024` live closures**) triggered a heap use-after-free in the closure allocator (`GHSA-23hx-9rxv-9qfp`).
3. **Undefined & Extreme C Type Layouts (`v3.8.1`–`v3.8.3`):**
   - Sub-8-byte vectors and `<1 x double>` have undefined System V x86-64 calling conventions where GCC and Clang disagree (`GHSA-5pc3-hr6f-q3mm`); `libffi` now rejects them with `FFI_BAD_TYPEDEF`.
   - Deeply nested structs (`>256` levels), degenerate nested aggregates, and oversized signatures are now rejected upfront rather than causing stack exhaustion or silent truncation (`GHSA-rg7h-586f-j3jq`, `GHSA-qpm4-52vm-3xff`).
4. **Cross-Boundary Information Leaks (`v3.8.3`):**
   - `ffi_call` previously leaked stale stack bytes into returned structs via unused argument registers (`GHSA-vw6q-85pv-vhgp`)—a subtle memory-disclosure vector across privilege or sandbox boundaries.
5. **Allocator Symbol Collisions (`v3.8.1`):**
   - Bundled `dlmalloc` symbols were previously non-static, risking silent interposition or ODR clashes with an application's own allocator (`mimalloc`, `jemalloc`, or Rust's global allocator); `v3.8.1` marks them `static` and emits `subsections_via_symbols` on Apple targets (`#1017`).

## 5. Cross-Platform, Android, and WebAssembly Implications

- **Android (ARM64, 16 KB Pages, SELinux W^X):** Android enforces strict W^X (`execmem` denied under SELinux) and mandates 16 KB ELF page alignment (see [Android 16 KB Page-Size Enforcement](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)). Because `libffi`'s static trampoline tables depend on exact host page-size alignment—and `v3.8.0` explicitly had to cache an "unsupported" verdict when host page sizes exceed trampoline table mappings—any Android app bundling `libffi` must validate static-trampoline page-size compatibility on 16 KB devices and avoid `RWX` fallback.
- **WebAssembly (`wasm32` / `wasm64` / Stack Switching):** `libffi` added Emscripten `wasm64` support in `v3.5.2`, fixed `>=2 GiB` linear-memory heap accesses (`#1062`), made closures compatible with **Wasm stack switching**, declared `EM_JS_DEPS` for newer Emscripten (`#1019`) in `v3.8.1`, and fixed Wasm variadic argument layout and padded unions (`GHSA-496g-xr45-r65g`, `GHSA-529m-c54w-f2mx`) in `v3.8.3` (compare [Emscripten 4.x & NativeAOT Wasm64/JSPI](./emscripten-4x-and-dotnet-10-11-nativeaot-2025-2026-emdawnwebgpu-wasm64-jspi-coreclr-mobile-c-abi-and-wasm-tradeoffs-for-id-and-roc-2026.md)).
- **Apple Silicon & Hardware Security (PAC / GCS / MTE):** Supporting ARMv8.3 Pointer Authentication (PAC) and ARMv9 Guarded Control Stack (GCS) inside dynamic trampolines requires architecture-specific assembly updates; pairing cross-language FFI testing with hardware sanitizers remains essential (see [ARM MTE, HWASan & Cross-Language FFI Sanitizers](./arm-mte-hwasan-gwp-asan-and-cross-language-ffi-sanitizers-2025-2026-rust-zig-and-android-16-17-for-id-fleet-and-roc-2026.md)).

## 6. Relevance to `developing-today/code` (`Roc`, `Rust`, `Zig`, `id`, `Fleet`)

1. **Keep `libffi` Out of Static Roc/Rust/Zig Host Boundaries:** For `id`, `Roc` platforms, and `Super`/`Fleet` native plugins where host-guest function signatures are known at build time, compile-time C ABI generation (`Diplomat`, `UniFFI`, or explicit `extern "C"` structs verified via `abi-cafe` and `libabigail`) completely avoids `libffi`'s trampoline attack surface, `>1024` closure limits, and runtime marshalling overhead (see [abi-cafe & libabigail Cross-Compiler C ABI Verification](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md) and [Diplomat 0.12–0.15 Zero-IDL Rust C ABI](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)).
2. **Enforce a `libffi >= 3.8.3` Floor in Nix / CI Toolchains:** Even when our own Rust/Roc binaries avoid `libffi`, build-time and scripting runtimes in Nixpkgs (CPython `ctypes`, Ruby, LLVM/GHC tooling) link `libffi.so.8`. Pinning `libffi >= 3.8.3` (already packaged in Debian as `3.8.3-2` as of Dec 20, 2026 — [Debian Sources](https://sources.debian.org/src/libffi/3.8.3-2/README.md)) eliminates silent `RWX` fallback, fork-mutable trampolines, stale stack-byte leaks, and Darwin arm64 `>1024` closure UAF without requiring ABI soname transitions.
3. **Avoid Unportable ABI Edge Cases Across Compilers:** `libffi`'s `GHSA-5pc3-hr6f-q3mm` (sub-8-byte vectors and `<1 x double>` where GCC and Clang disagree) and `GHSA-rwpw-56v4-44r3` (over-aligned by-value aggregates) are concrete reminders to forbid raw SIMD vectors, `__int128`, over-aligned structs, and variadics across DLL/plugin C ABI boundaries in `developing-today/code`, passing opaque pointers or flat `#[repr(C)]` descriptors instead (see also [ELF `IFUNC` & Safe CPU Dispatch](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)).

## 7. Related Catalog Entries

- [abi-cafe & libabigail `abidiff` Cross-Compiler C ABI Verification for Rust, Zig, and Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Android 16 KB Page-Size Enforcement (2025–2027): NDK r28, ELF `PT_LOAD`/`RELRO` & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
- [Diplomat 0.12–0.15 (2025–2026): Zero-IDL Rust C ABI FFI, Lifetimes, Kotlin, C++, Wasm & ICU4X](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
- [ELF `IFUNC` Relocation-Time Execution, Weird ELF Machines, `DT_RELR` & Safe CPU Dispatch](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)
- [Emscripten 4.x & .NET 10/11 NativeAOT (2025–2026): `emdawnwebgpu`, Wasm64, JSPI & Mobile C ABI](./emscripten-4x-and-dotnet-10-11-nativeaot-2025-2026-emdawnwebgpu-wasm64-jspi-coreclr-mobile-c-abi-and-wasm-tradeoffs-for-id-and-roc-2026.md)
- [ARM MTE, HWASan, GWP-ASan & Cross-Language FFI Sanitizers (2025–2026) for `id`, `Fleet`, and `Roc`](./arm-mte-hwasan-gwp-asan-and-cross-language-ffi-sanitizers-2025-2026-rust-zig-and-android-16-17-for-id-fleet-and-roc-2026.md)

## 8. Primary Sources

- [`libffi` GitHub Repository (`libffi/libffi`)](https://github.com/libffi/libffi)
- [`libffi` GitHub Releases (`v3.5.1` – `v3.8.3`, June 2025 – December 4, 2026)](https://github.com/libffi/libffi/releases)
- [Debian Sources: `libffi` `3.8.3-2` `README.md` (December 20, 2026)](https://sources.debian.org/src/libffi/3.8.3-2/README.md)
- [Ruby `ffi` `CHANGELOG.md` (Static trampoline closure allocation migration note, March 2026)](https://github.com/ffi/ffi/blob/master/CHANGELOG.md)
