# `rustc_codegen_gcc` and `gccrs` (2025–2026): `rustup` Nightly Preview, AArch64 `rustc` Bootstrap, Cross-Language LTO, the `bindgen` Gap, and Tradeoffs vs. LLVM & Cranelift for `id`, `fleet`, and Nix

- **Catalog lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Batch:** `research-library-lane3-b248-v1` (January 2, 2027)
- **Scope:** Architecture, 2025–2026 milestones, ABI/LTO boundaries, licensing, failure modes, and comparative tradeoffs across Rust's three codegen/compiler paths: **`rustc_codegen_gcc`** (`libgccjit` AOT backend for `rustc`), **`gccrs`** (independent GCC Rust front-end), **`rustc_codegen_cranelift`**, and default **LLVM** (`rustc_codegen_llvm`), with concrete implications for `developing-today/code` (`id`, `fleet`, Nix builds, and C/Rust FFI).

## 1. Executive Summary

For a decade, Rust relied on a single production compiler and code generator: `rustc` targeting LLVM. In 2025–2026, the GCC-based Rust ecosystem crossed two major usability thresholds:

1. **`rustc_codegen_gcc` (`cg_gcc`) entered official `rustup` nightly distribution** on January 23, 2026 (`rust-lang/rust#151156`) via two preview components for Linux `x86_64` hosts (`rustc-codegen-gcc-preview` and `gcc-x86_64-unknown-linux-gnu-preview`), enabling `-Zcodegen-backend=gcc` without hand-compiling a patched GCC fork ([Antoyo's Blog](https://blog.antoyo.xyz/); [LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)). By October 2026, failing Rust UI tests dropped to **20** (down from ~100 earlier), LTO and **cross-language LTO** with GCC C code were working, and on **November 3, 2026 (Progress Report #44)** `rustc_codegen_gcc` achieved a full **`rustc` bootstrap on AArch64** ([Antoyo's Blog](https://blog.antoyo.xyz/)).
2. **`gccrs` (GCC's native Rust front-end)** completed `core` 1.49 lowering (`17/17` issues closed) and advanced `core` typechecking (`19/30` closed, `63%`) and `Typecheck issues 16.1` (`33/36`, `91%`), running weekly Rust-for-Linux kernel CI with 6 core and 5 non-core contributors—though it remains an independent compiler catching up to modern stable Rust rather than a drop-in `rustc` replacement ([Rust-GCC/gccrs Milestones](https://github.com/Rust-GCC/gccrs/milestones); [LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf); [LWN: Gccrs after libcore](https://lwn.net/Articles/1040197/)).

For `developing-today/code`, **LLVM remains the default production backend** (and **Cranelift** remains the fast-debug/test backend), especially because GCC has no upstream WebAssembly backend and `rustup`'s GCC preview is currently Linux `x86_64` non-cross only. Where `rustc_codegen_gcc` becomes immediately valuable is **differential ABI/UB verification** (catching LLVM-specific assumptions across C/Rust boundaries), **GCC-compiled C/Rust cross-language LTO** on Linux server binaries (`fleet`), and **toolchain-diversity insurance** for Nix/Linux targets.

## 2. Two Distinct Architectures: `rustc_codegen_gcc` vs. `gccrs`

| Dimension | `rustc_codegen_gcc` (`cg_gcc`) | `gccrs` (GCC Rust front-end) | `rustc_codegen_cranelift` | `rustc_codegen_llvm` (Default) |
| :--- | :--- | :--- | :--- | :--- |
| **Front-end** | Upstream `rustc` (MIR/borrowck/macros) | Independent C++ front-end inside GCC | Upstream `rustc` | Upstream `rustc` |
| **Backend / IR** | `libgccjit` AOT -> GIMPLE -> RTL | Direct GCC GENERIC/GIMPLE -> RTL | Cranelift CLIF / AEGraph / ISLE | LLVM IR -> MachineIR |
| **Rust language parity** | 100% current `rustc` (20 failing UI tests, Oct 2026) | Catching up (`core` 1.49 typecheck 63%; `alloc` pending) | Near-full `rustc` (debug/dev focus) | Reference 100% |
| **Primary strength** | Non-LLVM CPUs (`m68k`, etc.), GCC optimizations, C/Rust GCC LTO | True second independent Rust compiler; zero LLVM/Rust bootstrap | Fast debug/test compile latency | Broadest targets (Wasm, Android, iOS, Windows, GPU), PGO/BOLT, ThinLTO |
| **`rustup` distribution** | Nightly preview (`x86_64-unknown-linux-gnu` only, Jan 2026) | Distributed via GCC (GCC 15/16), not `rustup` | Nightly preview (`rustup`) | Default stable/beta/nightly |
| **Toolchain license** | Crate Apache/MIT; linked toolchain **GPLv3+** (outputs unaffected) | **GPLv3+** with GCC Runtime Library Exception | Apache-2.0 / MIT | Apache-2.0 / MIT |

*Note on licensing:* As documented in [rust-lang/rustc_codegen_gcc](https://github.com/rust-lang/rustc_codegen_gcc), the `rustc_codegen_gcc` crate itself is dual Apache/MIT, but linking against `libgccjit` (GPLv3+) means a distributed `rustc` + `cg_gcc` toolchain binary falls under GPLv3+; **programs compiled with `rustc_codegen_gcc` do not become GPL**.

## 3. 2025–2026 Technical Milestones

### 3.1 `rustc_codegen_gcc` Progress (`#37` -> `#44`)

- **`rustup` Nightly Preview (Jan 23, 2026):** `rust-lang/rust#151156` (driven by Kobzol and Antoni Boucher) shipped two nightly preview components for Linux `x86_64`:
  ```bash
  rustup +nightly component add rustc-codegen-gcc-preview gcc-x86_64-unknown-linux-gnu-preview
  RUSTFLAGS="-Zcodegen-backend=gcc" cargo +nightly build
  ```
  Prior to this PR, every user had to build a patched GCC fork (`libgccjit`) and custom sysroot via `./y.sh prepare` and `./y.sh build --sysroot --release` ([rust-lang/rustc_codegen_gcc](https://github.com/rust-lang/rustc_codegen_gcc)).
- **LTO & Cross-Language LTO (late 2025 – Oct 2026):** Full LTO and **GCC cross-language LTO** (inlining across GCC-compiled C object files and `rustc_codegen_gcc`-compiled Rust object files) were fixed and validated, while **ThinLTO** remains early-stage (`5%` in [Progress Report #40](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-40); [LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)).
- **Mid-2026 Feature & ABI Parity ([Progress Report #43](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-43), Sep 1, 2026):** Landed **guaranteed tail calls**, `va_start`/`va_arg`, `f16`/`f128` core fallbacks, stack protector, section linking, `#[used]`, overaligned argument fixes, `try`/`catch` fixes, `m68k` target CPU mapping, `libcore` release-mode CI tests, and `host_tuple()` backend lookup.
- **UI Test Convergence & AArch64 Bootstrap (Oct–Nov 2026):** Failing `rustc` UI tests dropped to **20** ([LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)), `m68k` `rustc` compilation reached early bring-up, and **November 3, 2026 (Progress Report #44)** achieved full **`rustc` bootstrap on AArch64** ([Antoyo's Blog](https://blog.antoyo.xyz/)).

### 3.2 `gccrs` Progress (2025–2026)

- **Core library bring-up:** Fixed a severe type-checker copying bottleneck (where 5 lines of code triggered 65,000+ redundant copies, making compile speed "manageable now" though slower than `rustc`; [LWN](https://lwn.net/Articles/1040197/); [LPC 2026](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)). Completed `core` 1.49 lowering (`17/17`) and reached `19/30` (`63%`) on `core` 1.49 typechecking and `33/36` (`91%`) on `Typecheck issues 16.1` ([Rust-GCC/gccrs Milestones](https://github.com/Rust-GCC/gccrs/milestones)).
- **Kernel & BPF focus:** Added `offset_of!`, GATs, and Rust-for-Linux const generics; running weekly kernel CI; adding Compiler Explorer support for **GCC Rust targeting BPF** ([LPC 2026](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)).
- **Remaining gaps:** `alloc` crate compilation, full panicking/handler registration, specialization, trait upcasting, `use<...>` precise-capturing syntax, and upstream GCC patch-review throughput remain active bottlenecks.

## 4. Failure Modes, ABI Boundaries & the `bindgen` Gap

1. **The `bindgen` / `libclang` Dependency Gap:** Even when both C and Rust are compiled exclusively with GCC (`rustc_codegen_gcc` or `gccrs`), `bindgen` still requires `libclang` to parse C headers and emit Rust FFI bindings. At GNU Tools Cauldron and LPC 2026, maintainers outlined two long-term fixes: teaching `bindgen` to query GCC directly, or building a shared GCC-native binding generator emitting identical Rust code ([LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)).
2. **Thread-Safety & Parallel Codegen:** `cg_gcc` explicitly marks `supports_parallel` as false because `libgccjit` contexts are not thread-safe in the same way as parallel LLVM CGU workers ([Progress Report #37](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-37)), which can bottleneck wall-clock compile time on large multi-CGU workspaces compared to LLVM or Cranelift.
3. **Patched `libgccjit` Drift:** Upstream GCC review latency means `rustc_codegen_gcc` still relies on a forked/patched `libgccjit` (bundled automatically in the `rustup` preview component, or built from source for custom targets/cross-compilation).
4. **No WebAssembly / Limited Cross-Target Coverage:** GCC lacks an upstream WebAssembly target, and `rustup`'s preview currently covers only native `x86_64-unknown-linux-gnu` (no Android NDK, macOS, Windows, or Wasm targets via `rustup` yet).
5. **Debug & Inspection Ergonomics:** `cg_gcc` exposes rich GIMPLE/RTL/IPA dump flags (`CG_GCCJIT_DUMP_GIMPLE`, `CG_GCCJIT_DUMP_RTL`, `CG_GCCJIT_DUMP_TREE_ALL`, `CG_GCCJIT_DUMP_IPA_ALL`, `CG_GCCJIT_DUMP_ALL_MODULES` into `/tmp/reproducers/`) that make miscompilation bisecting against LLVM straightforward ([rust-lang/rustc_codegen_gcc](https://github.com/rust-lang/rustc_codegen_gcc)).

## 5. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Keep the 3-Backend Role Split Clear:**
   - **Production releases (`id`, `fleet`, Wasm, Android):** Stay on **LLVM** (plus PGO/BOLT where justified) for full target coverage (`wasm32`, Android 16 KB, ARM64EC/Apple Silicon) and ThinLTO.
   - **Fast local dev/test loops:** Use **`rustc_codegen_cranelift`** for debug builds ([Cranelift Backend Guide](https://xerj.org/rust/rustc-cranelift-codegen-backend)).
   - **Differential CI & Linux C/Rust LTO experiments:** Add an optional non-blocking nightly Linux `x86_64` CI lane running `RUSTFLAGS="-Zcodegen-backend=gcc"` via `rustup` preview on pure-Rust core crates (`id`, `fleet`) to surface LLVM-specific UB, alignment, or C-ABI assumptions early.
2. **Benchmark GCC vs. LLVM Codegen on Hot Numerical / FFI Loops:** For Linux `fleet` binaries that link GCC-built C libraries (e.g., OpenBLAS/system C dependencies in Nix), test `rustc_codegen_gcc` with cross-language LTO against LLVM + ThinLTO using existing `criterion`/`gungraun` harnesses before assuming LLVM always wins on every microkernel.
3. **Track `bindgen`-on-GCC for Nix Hermeticity:** Removing the `libclang` requirement from C-header binding generation would simplify purely GCC-based Nix Linux closures for `fleet` and kernel/eBPF tooling.

## 6. Related Catalog Entries

- [Cranelift 0.138 (AEGraph, ISLE, VeriISLE CI & Winch vs. LLVM for Rust, Roc & Wasmtime)](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)
- [LLVM 22–23, ClangIR, BOLT & Roc Zig Compiler (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- [abi-cafe & libabigail `abidiff` Cross-Compiler C-ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [cargo-pgo & LLVM BOLT for Rust (Profile-Guided & Post-Link Optimization Tradeoffs)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- [LLVM Cross-Language CFI & KCFI (Rust Sanitizer CFI, RFC 3855 & Mixed FFI/DLL Boundaries)](./llvm-cross-language-cfi-and-kcfi-2025-2026-rust-sanitizer-cfi-kcfi-arity-cfi-encoding-rfc-3855-android-gki-and-mixed-ffi-dll-boundaries-for-id-fleet-and-roc-2026.md)
- [cargo-zigbuild 0.20–0.25 (Rust Cross-Compilation, glibc Pinning & Zig 0.15/0.16)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
