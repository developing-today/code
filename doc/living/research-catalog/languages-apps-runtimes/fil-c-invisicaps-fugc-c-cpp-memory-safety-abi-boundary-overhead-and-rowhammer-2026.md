# Fil-C `0.679`–`0.688`: InvisiCaps, FUGC, Peregrine Cosmopolitan APEs, Whole-World C/C++ ABI Boundaries, `extern "fil-c"`, and Rowhammer (2026)

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`lane3-b077`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id`, `fleet`, `launchpad`, Nix (`filnix`) C/C++ dependency hardening, Rust/Zig C-FFI ABI boundaries (`OpenBLAS`, `SQLite`, `liblcf`, `DoltLite`, `OpenSSL`), and Threadripper ECC homelab threat modeling
- **Related catalog notes**:
  - [OpenBLAS Dynamic-Arch Woes, Fil-C, L3 Race Fixes, and Eigen Dec 2026 Zen 5 BLAS/LAPACK Benchmarks](./openblas-dynamic-arch-woes-fil-c-l3-race-fixes-and-eigen-dec-2026-zen5-blas-lapack-benchmarks-2026.md)
  - [Cosmopolitan Libc `5.0`–`5.1`: APE, TLS-CC, and `cosmo_dlopen` Foreign ABI (2026)](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
  - [`abi-cafe` and `libabigail` (`abidiff`): Cross-Compiler C ABI Verification for Rust, Zig, and Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [Miri Tree Borrows and BorrowSanitizer (2025–2026): Rust Aliasing Provenance and Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
  - [Hyperlight-Wasm `0.2.0` Double Sandbox vs. Bare Wasmtime for `fleet` and Roc Plugins (2026)](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)

## Executive Summary

**Fil-C** (`github.com/pizlonator/fil-c`, version **`0.688`** as of late 2026, built on **Clang `20.1.8`** supporting C17 and C++20) is a memory-safe C and C++ compiler and runtime engineered around the **GIMSO** (*"Garbage In, Memory Safety Out"*) principle: zero `unsafe` escape hatch, spatial + temporal memory safety enforced on stock `x86_64` and `ARM64` hardware, and near-drop-in source compatibility for existing C/C++ codebases ([`pizlonator/fil-c`](https://github.com/pizlonator/fil-c); [Manifesto](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)). Four 2026 developments define its practical boundaries for `developing-today/code`:

1. **InvisiCaps + FUGC Architecture**: Every 64-bit pointer retains its C layout in memory while carrying an invisible software capability (bounds + type metadata) in a second register in flight, paired with **FUGC** (concurrent, real-time, accurate garbage collection that zeroes freed object capabilities and redirects pointers to a free singleton so every use-after-free deterministically traps) ([Manifesto](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)).
2. **Whole-World ABI & `extern "fil-c"` Debate (Aug 2026)**: Because Fil-C forbids linking directly against ordinary ("Yolo-C") shared libraries, calling a Fil-C-hardened C library from standard Rust/Zig FFI is currently blocked without process/IPC isolation or compiler-level ABI integration. In August 2026, Domen Kožar (`filnix` / Nix ecosystem) called for **`extern "fil-c"`** in Rust (alongside Zig ABI exploration) so Rust can stay on the zero-overhead static-safety path while legacy C dependencies run safely under Fil-C ([*I want `extern "fil-c"`*, Aug 13, 2026](https://domenkozar.com/2026/08/13/i-want-extern-fil-c/)).
3. **Experimental `Peregrine Fil-C` Fat APEs (`musl`, `/opt/fil` `glibc`, and `cosmo`)**: Alongside native Linux `x86_64` and `aarch64` (`musl` and `/opt/fil` `glibc`), Fil-C added **Peregrine Fil-C**, combining a slim `libyolocosmo` + `usercosmo` Cosmopolitan runtime with `apelink`/`pecheck` to emit fat **APE** executables from a Linux `x86_64` host that run across **Linux `x86_64`, macOS `ARM64`, and Windows `x86_64`** ([`pizlonator/fil-c`](https://github.com/pizlonator/fil-c); [`build_yolocosmo.sh`](https://github.com/pizlonator/fil-c/blob/deluge/build_yolocosmo.sh)).
4. **Hardware Threat Boundary — Rowhammer on InvisiCaps (`arXiv:2610.33748`, Oct 2026)**: Researchers demonstrated that in Fil-C `0.679`, a 16-byte capability header stored inline in ordinary DRAM before heap objects lacks fault-integrity protection: a single `0 -> 1` bit flip in the upper-bound word **silently expands** permitted access by $2^k$ bytes with no panic or signal, exploited end-to-end on DDR3 and TRR-equipped DDR4 hardware to leak a tenant API key from **SQLite compiled under Fil-C** ([`arXiv:2610.33748`, Oct 24–29, 2026](https://arxiv.org/pdf/2610.33748)).

## 1. Architecture: InvisiCaps, FUGC, and Supported C/C++ Surface

- **InvisiCap Pointer Representation**: In memory, pointers remain 64-bit values (preserving `sizeof(void*) == 8`, struct layouts, and even `int`-`ptr` unions that ping-pong between integer and pointer members). In registers, pointers travel as a pair `(pointer, capability)`. Every dereference is checked against `[lower, upper)` and type metadata; violations panic deterministically rather than corrupting memory ([Manifesto](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)).
- **FUGC (Fil's Unbelievable Garbage Collector)**: All heap allocations — and heap-promoted stack allocations — are managed by a concurrent, real-time, accurate GC that never stops-the-world threads. `free()` zeroes the capability's bounds immediately (trapping any UAF before or after the next GC cycle) and redirects pointers to a free singleton so reclaimed memory is collected without dangling references.
- **Systems Compatibility**: Supports `pthreads`, `mmap`, signal handlers (including `malloc` inside signal handlers), C++ exceptions (`libunwind`), `setjmp`/`longjmp`, and `_Atomic` lock-free pointer algorithms. Non-atomic pointer data races cannot forge capabilities and at worst panic. **Inline assembly is disallowed**, and JIT/AOT codegen cannot bypass capability checks.
- **Distribution Licensing**: Mixed permissive/upstream licenses — runtime under `PAS-LICENSE.txt`, C++ libs (`libc++`/`libc++abi`) under LLVM license, plus `musl`, `glibc` (`/opt/fil`), or Cosmopolitan (`COSMO-LICENSE`) depending on flavor ([`pizlonator/fil-c`](https://github.com/pizlonator/fil-c)).

## 2. Comparison: Fil-C `0.688` vs. Rust/Zig FFI, ASan/MTE, and Wasmtime/Hyperlight

| Dimension | Fil-C `0.688` (InvisiCaps + FUGC) | Rust + `unsafe` C-FFI (`Yolo-C`) | ASan / HWASan / ARM MTE | Wasmtime / Hyperlight-Wasm |
| --- | --- | --- | --- | --- |
| **Memory-Safety Scope** | Whole-process spatial + temporal C/C++ safety; **no `unsafe` escape hatch** | Static safety in Rust; **unchecked** across C-FFI boundary | Tag/redzone probabilistic detection (bypassable by attackers) | Linear-memory sandbox (coarse process/module boundary; intra-C corruption possible) |
| **Runtime Overhead** | **Author-reported**: **1.5×** (good cases) to **~4×** (worst cases) vs. normal C | ~1.0× native speed | ASan ~2×; MTE low overhead but tag-collision bypassable | ~1.5×–2× Wasm execution + host-call marshaling |
| **ABI & Shared Libraries** | **Whole-world Fil-C ABI**; cannot directly link standard `.so`/`.dll` without FFI/ABI bridge | Standard System V / Win64 C ABI (`dlopen`, `.so`, `.dll`) | Standard C ABI (partial instrumentation possible for ASan) | WIT Component Model / WASI `0.3` / C-ABI host shims |
| **Platform Support** | Native **Linux `x86_64`/`ARM64`**; experimental **Peregrine APE** (Linux/macOS ARM64/Win `x86_64`); **no Android/Wasm** | Linux, macOS, Windows, Android, iOS, Wasm | Linux, Android (MTE/HWASan), macOS, Windows | Linux, macOS, Windows, Android, Browser |
| **DRAM Rowhammer Resilience** | Vulnerable to inline capability bit-flips without ECC (`arXiv:2610.33748`) | Vulnerable to direct data/pointer flips without ECC | Vulnerable without ECC | Vulnerable without ECC |

## 3. Verified Failure Modes, Performance Reality & Threat-Model Limits

1. **Whole-World Recompilation Tax**: Unlike ASan or Wasm sandboxing of a single plugin, Fil-C requires recompiling the entire process and its C/C++ dependency graph (e.g., via Nix/`filnix`). Until `extern "fil-c"` exists in `rustc` or Zig, Rust binaries cannot link a single Fil-C-compiled `.a`/`.so` library in-process ([Domen Kožar, Aug 2026](https://domenkozar.com/2026/08/13/i-want-extern-fil-c/)).
2. **Unsuitable for SIMD/BLAS Hot Loops**: Disallowing inline assembly and adding 1.5×–4× capability/GC overhead makes Fil-C a poor fit for numeric microkernels like `OpenBLAS` (where pure-Rust `faer`/`colmat` or native SIMD kernels belong). Its sweet spot is **network-facing or untrusted-input C/C++ daemons, parsers, and CLIs** (OpenSSL, SQLite, CPython, Polkit, archive/media decoders) where 1.5×–4× CPU cost is invisible compared to I/O.
3. **Inline-Assembly & Pointer-to-Int Edge Cases**: Codebases relying on hand-written assembly or round-tripping pointers through strings/opaque integer encodings (e.g., parts of Nginx or LibreOffice) require targeted patches.
4. **Software Capabilities Do Not Defeat Rowhammer (`arXiv:2610.33748`)**: Because Fil-C `0.679` stores capability bounds in ordinary DRAM without cryptographic authentication or ECC, a physical Rowhammer `0 -> 1` flip in an upper-bound word expands access silently — breaking tenant isolation in a Fil-C SQLite credential service even on TRR-equipped DDR4 ([`arXiv:2610.33748`](https://arxiv.org/pdf/2610.33748)). Running Fil-C on **ECC memory** (e.g., Threadripper server DRAM) remains mandatory for multi-tenant hardware-fault threat models.

## 4. Fact vs. Vendor/Author Claim vs. Speculation

- **Verified facts**: Fil-C `0.688` is built on Clang `20.1.8` (C17/C++20) with InvisiCaps + FUGC, no `unsafe` keyword, and no inline assembly; native Linux `x86_64`/`ARM64` (`musl` and `/opt/fil` `glibc`) plus experimental Peregrine Cosmopolitan fat APEs (`apelink`/`pecheck`); whole-world ABI incompatibility with standard Yolo-C shared libraries; `arXiv:2610.33748` (Oct 2026) physical DDR3/TRR-DDR4 Rowhammer upper-bound bit-flip exploit against Fil-C `0.679` SQLite.
- **Author claims**: 1.5×–4× slowdown relative to normal C; "more likely than not" zero-change compilation for most C/C++ libraries; FUGC real-time zero-pause concurrency.
- **Speculation / open questions**: Whether `rustc` or Zig will adopt an `extern "fil-c"` / capability-aware FFI ABI in 2027, whether Fil-C will add software integrity checks (e.g., XOR/MAC or redundant bounds) to mitigate Rowhammer on non-ECC DRAM, and whether Peregrine APEs will stabilize for CI-distributed Nix/CLI tooling.

## 5. Concrete Relevance to `developing-today/code`

1. **Right Tool per Boundary**:
   - **Numeric/SIMD kernels (`OpenBLAS`)**: Do **not** use Fil-C; stick to pure-Rust `faer`/`colmat` or audited native SIMD.
   - **Untrusted C/C++ plugins & Android/Wasm (`id`, `roc-arcade`)**: Fil-C has **no Android or Wasm target** and cannot link directly into standard Rust `.so` binaries; keep **Wasmtime/WASI `0.3`** or **Hyperlight-Wasm** for cross-platform untrusted C/C++ isolation.
   - **Standalone Linux/Nix C/C++ services & CLIs (`fleet`, `homelab`)**: Track **`filnix`** (Nixpkgs-on-Fil-C) and **Peregrine Fil-C** for hardening standalone legacy C utilities (e.g., `sqlite3`, `openssl`, media/archive parsers) on our **ECC Threadripper homelab**, where ECC closes the `arXiv:2610.33748` DRAM bit-flip vector.
2. **Track `extern "fil-c"` for Future Rust C-FFI**: If `rustc` or Zig lands an `extern "fil-c"` ABI bridge, it would let `id` and `fleet` compile legacy C dependencies (such as `liblcf` or `DoltLite` C storage) with full spatial/temporal safety on Linux without paying an IPC/Wasm serialization boundary.

## References

1. [GitHub — `pizlonator/fil-c` (`Fil-C 0.688`, Clang `20.1.8`, Licensing, Native Linux & Experimental Peregrine APEs)](https://github.com/pizlonator/fil-c)
2. [GitHub — `pizlonator/llvm-project-deluge` — *The Fil-C Manifesto: Garbage In, Memory Safety Out!* (InvisiCaps, FUGC, 1.5×–4× overhead)](https://github.com/pizlonator/llvm-project-deluge/blob/deluge/Manifesto.md)
3. [arXiv `2610.33748` — *A Rowhammer attack on Fil-C's software capabilities* (Oct 24–29, 2026, Fil-C `0.679` DDR3/TRR-DDR4 SQLite exploit)](https://arxiv.org/pdf/2610.33748)
4. [Domen Kožar — *I want `extern "fil-c"`* (Aug 13, 2026; Rust/Zig FFI boundary & `filnix` Nix dependency-graph builds)](https://domenkozar.com/2026/08/13/i-want-extern-fil-c/)
5. [GitHub — `pizlonator/fil-c/blob/deluge/build_yolocosmo.sh` & `package-build.sh` (Peregrine Fil-C Cosmopolitan fat APEs for `x86_64`/`aarch64`)](https://github.com/pizlonator/fil-c/blob/deluge/build_yolocosmo.sh)
6. [GNU Gnulib Manual — Platform & libc testing status including Fil-C (Oct 28, 2026)](https://www.gnu.org/software/gnulib/manual/gnulib.html)
