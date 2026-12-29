# WebAssembly Micro Runtime (WAMR) `2.4.0`–`2.4.6` (2025–2026): AOT/XIP, Fast Interpreter, Nov 2026 Security Wave, Org Move, and Comparison vs. Wasmtime Pulley & Wasmer 7.2

- **Slug:** `wamr-240-to-246-2025-2026-aot-fast-interpreter-nov-2026-cves-org-move-and-vs-wasmtime-pulley-for-id-fleet-and-embedded-2026`
- **Category / Lane:** `languages-apps-runtimes` (Research Library Lane 3)
- **Status:** `researched`
- **Last Researched (UTC):** `2026-12-27`
- **Next Refresh Target:** `2027-06-27` (or upon WAMR `2.5.x` / `3.0` or WASI Preview 2/3 Component Model support)
- **Upstream Repositories:** [`wasm-micro-runtime/wasm-micro-runtime`](https://github.com/wasm-micro-runtime/wasm-micro-runtime) (migrated from `bytecodealliance/wasm-micro-runtime` in 2026), [`wasm-micro-runtime/wamr-rust-sdk`](https://github.com/wasm-micro-runtime/wamr-rust-sdk)
- **License:** Apache-2.0 with LLVM Exception
- **Tracking Epic:** `Refs #20785`

## 1. Executive Summary

WebAssembly Micro Runtime (**WAMR**) is a C-based, small-footprint WebAssembly runtime originally created at Intel and incubated in the Bytecode Alliance before migrating in 2026 to its standalone [`wasm-micro-runtime`](https://github.com/wasm-micro-runtime/wasm-micro-runtime) GitHub organization. Unlike Rust-native server runtimes such as Wasmtime and Wasmer, WAMR targets resource-constrained embedded, IoT, TEE/SGX, Android, and edge hosts by combining five execution tiers—classic interpreter, fast interpreter, ahead-of-time (**AOT**) via LLVM-backed `wamrc` with a custom in-process module loader and Execution-In-Place (**XIP**), Fast JIT, and LLVM multi-tier JIT—behind a compact C VMcore API and `wasm-c-api`.

Across the `WAMR-2.4.0` through `WAMR-2.4.6` (Nov 16, 2026) cycle, WAMR landed extended constant expressions (bumping `AOT_CURRENT_VERSION`), default AOT `memory64` software bounds checks, default `WAMR_BUILD_WASI_EPHEMERAL_NN`, shared-heap improvements, LLVM 18 static PGO for `wamrc`, and ESP32-P4/C5 + Zephyr CI support—while also experiencing a notable **C memory-safety CVE wave** in late 2025 (`CVE-2025-64704`, `CVE-2025-64713` fixed in `2.4.4`) and November 2026 (`CVE-2026-54912`, `CVE-2026-54913`, `CVE-2026-54914` fixed in `2.4.5`/`2.4.6`). Meanwhile, an independent IEEE DCOSS-IoT 2026 evaluation (`treVM`, `arXiv:2604.27570v1`) showed that while WAMR's static flash footprint is tiny, its **fast interpreter's peak dynamic RAM** can exceed Wasmtime's on constrained microcontrollers. For `developing-today/code`, this draws a sharp architectural boundary: keep **Wasmtime 52** (`Pulley` + WASI 0.3 async + Component Model) as the default plugin host for `id`, `fleet`, and `roc`, and reserve **WAMR `>= 2.4.6` AOT-only** strictly for ultra-constrained C/MCU or no-JIT XIP environments where Component Model / WIT is unnecessary.

## 2. Architecture & Execution Modes

WAMR is structured around three primary components:

1. **`VMcore` (embeddable C library, `libiwasm`)**: Implements module loading, validation, linear memory/table/heap management, native C symbol registration (`wasm_runtime_register_natives`), and optional `wasm-c-api` compatibility.
2. **`iwasm` (CLI host / mini-product)**: Standalone runner supporting Linux, Linux SGX, macOS, Windows (MSVC/MinGW), Android, and RTOS targets (Zephyr, ESP-IDF/FreeRTOS, NuttX, RT-Thread, VxWorks, AliOS-Things).
3. **`wamrc` (LLVM-based AOT compiler)**: Cross-compiles `.wasm` modules into WAMR's custom `.aot` binary format (`AOT_CURRENT_VERSION`), enabling near-native execution without shipping LLVM or JIT `RWX` pages on the target device.

| Execution Mode                | Mechanism                                                                         | Target Use Case                             | Key Trade-off                                                                                  |
| :---------------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------ | :--------------------------------------------------------------------------------------------- |
| **Classic Interpreter**       | Direct bytecode dispatch                                                          | Ultra-minimal RAM, broad arch portability   | Slowest execution; avoids fast-interp two-pass constant table overhead                         |
| **Fast Interpreter**          | Two-pass pre-compiled internal IR (`WAMR_BUILD_FAST_INTERP=1`)                    | Fast startup on no-JIT targets without AOT  | Higher peak dynamic RAM; historically larger loader attack surface (`CVE-2026-54912`)          |
| **AOT + XIP (`wamrc`)**       | Pre-compiled native machine code loaded by WAMR's self-implemented ELF/AOT loader | Production embedded, MCU, Android W^X, SGX  | Requires build-time target/CPU pinning and matching `AOT_CURRENT_VERSION`                      |
| **Fast JIT**                  | Single-pass lightweight JIT                                                       | Fast compile-to-run on desktop/edge servers | Requires executable JIT memory (`W^X` / `MAP_JIT` / SELinux constraints)                       |
| **LLVM JIT / Multi-tier JIT** | Fast JIT warm-up promoted to LLVM optimizing JIT                                  | Long-lived compute-heavy workloads          | Large runtime binary (~14.7–25.6 MB full `iwasm` bundles vs. ~234–244 KB GC+EH minimal builds) |

WAMR supports X86-64, X86-32, ARM/Thumb (Cortex-M7/A15 tested), AArch64 (Cortex-A53/A57 tested), RISC-V 32/64 (`LP64`/`LP64D`), Xtensa, MIPS, and ARC, with choice of `libc-builtin` (tiny embedded subset) or `libc-wasi` (WASI Preview 1 + `wasi-threads` + POSIX/Berkeley sockets + `wasi_ephemeral_nn`).

## 3. History & `2.4.0`–`2.4.6` Evolution (2025–2026)

- **Governance & Repository Move (2026):** Originating at Intel and maturing under the Bytecode Alliance, WAMR relocated its repositories in 2026 to the standalone [`wasm-micro-runtime`](https://github.com/wasm-micro-runtime/wasm-micro-runtime) organization (including `wamr-rust-sdk` and `wamr-app-framework`). GitHub redirects preserve existing remotes, though Nix flakes and Cargo git dependencies should update canonical URLs over time.
- **`WAMR-2.4.0`–`2.4.3` (2025):**
  - Added **extended constant expressions** (`#4432`) and bumped `AOT_CURRENT_VERSION` (`#4511`), invalidating older `.aot` artifacts.
  - Enabled **AOT `memory64` software bounds checks by default** (`#4350`) and **`WAMR_BUILD_WASI_EPHEMERAL_NN` by default** (`#4381`), deprecating the legacy WAMR-specific `wasi_nn` module (`#4382`) and dropping legacy ABI claims in OpenVINO and `llama.cpp` backends (`#4468`).
  - Landed **shared heap enhancements** for Interpreter and AOT (`#4400`), `wasm_runtime_instantiate_ex2` (`#4444`), SIMD support in the fast interpreter (`#4131`), AOT static PGO updated for LLVM 18 with CoreMark CI (`#4345`), ESP32-P4 / ESP32-C5 support (`#4270`), Zephyr CI (`#4336`), and `wasi_socket_ext.c` / `lib-socket` `EAI_*` error-reporting fixes (`#4476`, `#4498`).
- **`WAMR-2.4.4` (Nov 24, 2025):** Security release fixing `CVE-2025-64704` (classic interpreter crash on SIMD `v128.store` under per-instance running mode) and `CVE-2025-64713` (unbalanced stack operation during fast-interpreter validation), plus rejecting unsupported SIMD opcodes in fast-interp on non-POSIX platforms (`#4723`).
- **`WAMR-2.4.5` (Jun 28, 2026) & `WAMR-2.4.6` (Nov 16, 2026, commit `0fa4211`):** Security and maintenance releases addressing the November 2026 CVE wave (`CVE-2026-54912`, `CVE-2026-54913`, `CVE-2026-54914`) across interpreter loading and WASI `poll_oneoff`, alongside signed release tarballs for full `iwasm` and minimal `iwasm-gc-eh` builds.

## 4. Security Posture & Failure Modes

Because WAMR's core loader, validator, and WASI wrapper are written in C, untrusted `.wasm` ingestion carries a materially higher memory-corruption risk profile than Rust-based runtimes when running interpreter or WASI-socket workloads:

| Advisory             | Affected Versions / Config                                          | Root Cause & Impact                                                                                                                                                                                                                | Fix                                    |
| :------------------- | :------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------- |
| **`CVE-2026-54912`** | `< 2.4.5` with `WAMR_BUILD_FAST_INTERP=1`                           | Two-pass fast interpreter loader (`core/iwasm/interpreter/wasm_loader.c`) makes inconsistent constant-table decisions between sizing and emitting passes, causing a **heap buffer overflow**.                                      | `WAMR-2.4.5`+ (or disable fast interp) |
| **`CVE-2026-54913`** | `< 2.4.5` default no-GC (`WASM_ENABLE_GC=0`), classic & fast interp | `load_init_expr` accepts non-reference heap-type bytes for `ref.null` while local `WASMValue cur_value` is not zero-initialized; **leaks host stack memory** to guest (4 bytes for `i64`/`f64`, up to 12 bytes per `v128` global). | `WAMR-2.4.5`+                          |
| **`CVE-2026-54914`** | `< 2.4.5` with `libc-wasi`                                          | `wasi_poll_oneoff` in `core/iwasm/libraries/libc-wasi/libc_wasi_wrapper.c` allows a **heap buffer overflow** in the output buffer with partly attacker-controlled event data.                                                      | `WAMR-2.4.5`+                          |
| **`CVE-2025-64704`** | `< 2.4.4` classic interp                                            | Insufficient validation on SIMD `v128.store` under per-instance running mode causes host `SIGSEGV` crash.                                                                                                                          | `WAMR-2.4.4`+                          |
| **`CVE-2025-64713`** | `< 2.4.4` fast interp                                               | Unbalanced stack operation when validating special opcode combinations.                                                                                                                                                            | `WAMR-2.4.4`+                          |

**Operational failure modes:**

- **AOT ABI version skew:** `AOT_CURRENT_VERSION` bumps (such as `#4511` for extended-const) break pre-compiled `.aot` artifacts; any cached `.aot` bundle must key on `(wamr_version, aot_version, target_triple, cpu_features)`.
- **Fast-interpreter RAM spikes:** Pre-compiling Wasm bytecode into WAMR's internal fast-interp IR allocates transient and persistent tables that can exhaust SRAM on MCU targets.
- **Unverified third-party `.aot` files:** Loading untrusted pre-compiled `.aot` native code bypasses Wasm bytecode validation—only `.aot` binaries compiled and signed by a trusted build pipeline (`wamrc`) should ever be loaded.

## 5. Benchmarks & Footprint (Upstream Claims vs. Independent Evidence)

- **Upstream-reported static text size (Cortex-M4F, `bloaty`, with tail-call + bulk memory + shared memory):**
  - AOT runtime core: **~29.4 KB**
  - Classic interpreter: **~56.3 KB**
  - Fast interpreter: **~58.9 KB**
  - `libc-wasi`: **~21.4 KB**; `libc-builtin`: **~3.7 KB**
  - Release artifact contrast (`WAMR-2.4.6`): minimal `iwasm-gc-eh` Linux x86_64 tarball is **234 KB**, whereas full multi-tier `iwasm` (with LLVM JIT) is **25.6 MB**.
  - _Caveat:_ These Cortex-M4F numbers are **upstream-reported** build-size measurements and exclude application heap, linear memory pages, and JIT code caches.
- **Independent academic evaluation (`treVM`, Lavandier et al., IEEE DCOSS-IoT 2026, `arXiv:2604.27570v1`):**
  - Evaluated WAMR (classic), WAMR Fast, Wasmi, Wasmtime (Pulley / No-SIMD), Wasm Interpreter, and Wasefire across four constrained MCUs (`RP2350`, `ESP-WROOM-32`, `nRF52840`, `ESP32-C6`).
  - **Key verified finding:** While WAMR's static binary footprint is small, WAMR's **dynamic memory consumption peaks significantly higher than Wasmtime** on several workloads—specifically, WAMR's fast interpreter ran out of memory on the `nsichneu` benchmark on **every tested MCU except Raspberry Pi Pico 2 (`RP2350`)**.
  - The authors also highlighted Wasmtime's qualitative advantage for Rust-based embedded hosts: native Rust `async/await` integration and memory safety without a C FFI boundary.

## 6. Standards, WASI & Cross-Platform / Android / Wasm Implications

- **Wasm Post-MVP Coverage:** WAMR implements `wasm-c-api`, 128-bit SIMD, Reference Types, Bulk Memory, Shared Memory, Memory64 (AOT software bounds checks default-on in `2.4.x`), Tail-Call, GC, Exception Handling, Branch Hinting, and Extended Constant Expressions.
- **WASI & Component Model Gap:** WAMR's built-in WASI layer remains **WASI Preview 1** (`libc-wasi`, `wasi-threads`, `wasi_ephemeral_nn`, socket extensions). Unlike [Wasmtime 52](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md) (which ships WASI 0.3 async + full Component Model / WIT) or [Wasmer 7.2](./wasmer-60-to-72-2025-2026-wasix-dynamic-linking-dylink0-cranelift-exceptions-llvm-21-vs-wasmtime-component-model-for-fleet-and-id-2026.md) (WASIX + `dylink.0`), WAMR does **not** natively run WASI 0.2/0.3 Component Model plugins.
- **Android & 16 KB Page Alignment:** Embedding `libiwasm.so` on Android (`API 35+` / NDK r29–r31) benefits from WAMR's **AOT + XIP** mode because Android's SELinux W^X policies restrict writable-executable JIT mappings in untrusted apps. However, any `libiwasm.so` packaged via Gradle/Cargo must still satisfy 16 KB ELF `PT_LOAD` alignment and avoid `WAMR_BUILD_FAST_INTERP=1` on untrusted modules unless pinned to `>= 2.4.6`.
- **Rust Host Integration (`wamr-rust-sdk`):** Embedding WAMR in Rust requires a CMake/C toolchain build (`wamr-sys` / `wamr-rust-sdk`) and crosses an `unsafe` C FFI boundary, adding Nix cross-compilation complexity compared to pure-Rust Wasmtime or Wasmi.

## 7. Comparison vs. Wasmtime 52 Pulley & Wasmer 7.2

| Dimension                               | WAMR `2.4.6`                                                    | Wasmtime `52` (Pulley / Cranelift)                                              | Wasmer `7.2` (WASIX / LLVM 21)               |
| :-------------------------------------- | :-------------------------------------------------------------- | :------------------------------------------------------------------------------ | :------------------------------------------- |
| **Implementation Language**             | C (VMcore) + C++/LLVM (`wamrc`)                                 | Rust (memory-safe core + Pulley)                                                | Rust + Cranelift/LLVM                        |
| **Smallest Runtime Footprint**          | ~29.4 KB AOT text (Cortex-M4F, upstream)                        | Larger static binary; lower peak RAM than WAMR Fast on MCU benchmarks (`treVM`) | Server/edge-sized binary                     |
| **No-JIT / W^X Strategy**               | `wamrc` AOT/XIP or Classic/Fast Interp                          | Pulley portable bytecode interpreter or pre-compiled `.cwasm`                   | Pre-compiled artifacts / Singlepass          |
| **WASI / Component Model**              | WASI P1 + `wasi-threads` + `wasi_ephemeral_nn`                  | Full Component Model + WIT + WASI 0.2/0.3 async                                 | WASI P1 + WASIX (`dylink.0` dynamic linking) |
| **Untrusted Multi-Tenant Safety**       | C memory-safety exposure (`CVE-2026-54912..54914`)              | Rust memory safety + fuel/epoch + Pulley                                        | Rust memory safety + WASIX isolation         |
| **Best Fit in `developing-today/code`** | MCU / ESP32-class firmware or ultra-tiny C/XIP Android AOT edge | Default plugin host for `id`, `fleet`, `roc`, and `launchpad`                   | Legacy POSIX-like Wasm apps needing WASIX    |

## 8. Concrete Relevance to `developing-today/code`

1. **`id`, `fleet`, and `roc` Plugin Hosting:** Do **not** replace Wasmtime 52 with WAMR for general `id`/`fleet`/`roc` plugins. Our plugin roadmap relies on WIT / Component Model and WASI 0.3 async streams ([WASI 0.3.3](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)), plus Rust-native async/memory-safety guarantees that WAMR's C loader lacks.
2. **Homelab / Embedded MCU Nodes (e.g., ESP32-class controllers):** If we ever ship hot-updatable Wasm applets to ESP32-C6 / ESP32-P4 / RP2350 hardware, evaluate **WAMR `>= 2.4.6` AOT-only** (not Fast Interpreter, due to `treVM`'s peak-RAM OOM findings and `CVE-2026-54912`) head-to-head against **Wasmtime Pulley** and **Wasmi**.
3. **Android Offline/No-JIT Compute Modules:** For purely numeric or self-contained Wasm modules compiled by our own CI (`wamrc` + `wasm-opt`), WAMR AOT offers a tiny (~30–250 KB) C-embeddable option—provided we pin `WAMR >= 2.4.6`, sign `.aot` outputs, and verify 16 KB ELF alignment under [Android NDK r29–r31](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md).
4. **Nix / Cloudflare R2 Build Hygiene:** If `wamrc` is ever added to Nix toolchains, pin the new `wasm-micro-runtime/wasm-micro-runtime` org URL and encode `AOT_CURRENT_VERSION` in the derivation cache key to prevent silent `.aot` incompatibility across updates.

## 9. Related Catalog Articles & Newly Queued Topics

### Cross-Linked Catalog Articles

- [Wasmtime 52 & Dec 2026 Security Wave: Pulley, `.cwasm`, Fuel & WASI 0.3](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
- [Wasmer 6.0–7.2: WASIX Dynamic Linking (`dylink.0`), Cranelift Exceptions & LLVM 21](./wasmer-60-to-72-2025-2026-wasix-dynamic-linking-dylink0-cranelift-exceptions-llvm-21-vs-wasmtime-component-model-for-fleet-and-id-2026.md)
- [WASI 0.3.3: Cooperative Threading, HTTP Filter World & Rust `wasm32-wasip3`](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)
- [Extism vs. Wasmtime WIT & Hyperlight-Wasm for `id`, `fleet` & `roc` Plugins](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
- [Binaryen `wasm-opt` 125–134a: Wasm 3.0, Stack Switching, FP16 SIMD & `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
- [Android NDK r29–r31 Beta 1: API 37, Clang & LLDB/APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)

### Newly Queued Follow-Up Topics

- **`wasmi` (`wasmi-labs/wasmi`) & `treVM` Embedded Rust Wasm Runtimes (2026):** Deep-dive on `wasmi`'s register-machine interpreter, fuel metering, and `no_std` MCU/Android footprint vs. Wasmtime Pulley and WAMR AOT.
- **`rustix` `1.0`–`1.1` Direct Linux Syscalls (`linux_raw`) vs. `libc` ABI Boundaries:** Evaluating `rustix` for eliminating glibc/musl FFI overhead and `io_uring` wrappers in `id` and `fleet`.
- **`gobley` (`gobley.dev`) Kotlin Multiplatform + UniFFI Gradle Pipeline:** Evaluating `gobley` vs. `cargo-ndk` + `uniffi-bindgen-kotlin-jni` for `id` Android/KMP builds.

## 10. Primary Sources & Citations

1. [WAMR GitHub Repository (`wasm-micro-runtime/wasm-micro-runtime`)](https://github.com/wasm-micro-runtime/wasm-micro-runtime) — Org migration notice, architecture, Cortex-M4F `bloaty` text sizes, Wasm post-MVP feature list, Apache-2.0 with LLVM Exception license.
2. [WAMR Releases (`WAMR-2.4.0`–`WAMR-2.4.6`)](https://github.com/bytecodealliance/wasm-micro-runtime/releases) — Release notes for `WAMR-2.4.6` (Nov 16, 2026), `WAMR-2.4.5` (Jun 28, 2026), `WAMR-2.4.4` (Nov 24, 2025), `AOT_CURRENT_VERSION` bump (`#4511`), default AOT `memory64` software bounds checks (`#4350`), and `WAMR_BUILD_WASI_EPHEMERAL_NN` (`#4381`).
3. [CVE-2026-54912 (Tenable / ENISA EUVD-2026-117617)](https://www.tenable.com/cve/CVE-2026-54912) — Two-pass fast interpreter loader heap buffer overflow (`WAMR_BUILD_FAST_INTERP=1`, fixed in `2.4.5`).
4. [CVE-2026-54913 (CVE.org Record)](https://www.cve.org/CVERecord?id=CVE-2026-54913) — Missing `ref.null` heap-type validation in `load_init_expr` leaking host stack memory when `WASM_ENABLE_GC=0` (fixed in `2.4.5`).
5. [CVE-2026-54914 (CVE.org Record)](https://www.cve.org/CVERecord?id=CVE-2026-54914) — Heap buffer overflow in `wasi_poll_oneoff` output buffer (fixed in `2.4.5`).
6. [CVE-2025-64704 (SentinelOne Vulnerability Database)](https://www.sentinelone.com/vulnerability-database/cve-2025-64704/) — SIMD `v128.store` crash in WAMR `< 2.4.4`.
7. [A. Lavandier, B. Buil, C. Gaber, E. Baccelli, _treVM: Tiny Rust Embedded Virtual Machines with WASM on Variable Resource-Constrained Hardware_ (IEEE DCOSS-IoT 2026, `arXiv:2604.27570v1`)](https://arxiv.org/html/2604.27570v1) — Independent MCU evaluation across RP2350, ESP-WROOM-32, nRF52840, and ESP32-C6 showing WAMR Fast peak dynamic RAM OOM on `nsichneu` vs. Wasmtime.
