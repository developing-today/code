# Wasmer `6.0` → `7.2` (2025–2026): WASIX Dynamic Linking (`dylink.0`, `dlopen`), Cranelift Exceptions, LLVM 21, and Async API vs. Wasmtime & Component Model for `Fleet` and `id`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Wasmer 7.0 Release Blog (Jan 30, 2026)](https://wasmer.io/posts/wasmer-7) and [`wasmerio/wasmer` `CHANGELOG.md` (`7.1.0`, `7.2.0-rc.1` Jun 24, 2026)](https://github.com/wasmerio/wasmer/blob/main/CHANGELOG.md)
  - [Wasmer 6.0 Release Blog — Near-Native LLVM Speeds & Exceptions (Apr 25, 2025)](https://wasmer.io/posts/announcing-wasmer-6-closer-to-native-speeds)
  - [Dynamic Linking in WebAssembly with WASIX (Feb 10, 2026)](https://wasmer.io/posts/dynamic-linking-in-wasm-wasix)
  - [`wasix-org/wasixcc` Clang Wrapper (`-sWASM_EXCEPTIONS`, `-sPIC`, `-sMODULE_KIND=dynamic-main`)](https://github.com/wasix-org/wasixcc)
  - [WASIX Documentation](https://www.wasix.org/docs/) and [WebAssembly Sandboxing Comparison (Zylos, Mar 2026)](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)

## 1. Executive Framing: Two Divergent Visions of Server-Side WebAssembly ABI

Our existing Lane 3 WebAssembly research centers on **Wasmtime 48 LTS**, **Extism**, and **Hyperlight-Wasm**, which bet on the Bytecode Alliance's **WASI 0.2 / 0.3 Component Model (`WIT`)**—zero shared linear memory, explicit capability handles, and static component composition.

**Wasmer** (`6.0` → `7.0` → `7.1` → `7.2.0-rc.1` across 2025–2026) represents the polar opposite bet via **WASIX** (a POSIX-extended superset of WASI Preview 1): bringing traditional OS semantics—`posix_spawn`, pipes, sockets, threading, `libffi`, and in **Wasmer 7.0 (Jan 2026)** full **ELF-style dynamic linking (`dylink.0` + `dlopen`/`dlsym`)**—directly into WebAssembly so existing C, C++, Python (`numpy`, `pydantic`, `SQLAlchemy`), and PHP workloads run unmodified.

## 2. Release Evolution (`6.0` → `7.2.0-rc.1`, Apr 2025 – Sep 2026)

| Release                    | Verified Date | Key Runtime, Compiler & ABI Changes                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| :------------------------- | :------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`6.0`**                  | Apr 25, 2025  | Packaged all backends together with runtime switching (`--v8`, `--jsc`, LLVM, Cranelift, Singlepass); zero-cost Wasm Exceptions (LLVM, V8, JS; 3–4x PHP speedup); vendor-reported LLVM speeds reaching **95% of native on Coremark** (up from 90% in v5), **80% on WordPress cold starts** (up from 54%), and **69% on PHPBench** (up from 37%); WASIX `posix_spawn` + COW inode caching; revamped dynamic Wasm-C-API.                                                     |
| **`7.0`**                  | Jan 30, 2026  | **Full WASIX dynamic linking** (`needed` modules + `dlopen`/`dlsym`); **experimental Async API** across Singlepass, Cranelift, and LLVM (unlocking greenlet/async Python); **Cranelift Wasm Exceptions** wired to system `libunwind` for unified unwinding across compilers; **Singlepass RISC-V + multi-value** and **LLVM RV32gc**; **LLVM 21** upgrade with selective optimization skipping on huge functions (cutting Python LLVM compile time from **~90s to ~10s**). |
| **`7.1.0` → `7.2.0-rc.1`** | Mar–Jun 2026  | CLI package inspection (`package show`), incremental runtime/CLI refinements; followed by **Wasmer Swift SDK for iOS & macOS** (Sep 22, 2026) and Wasmer Edge QuickJS Node.js / CDN caching (Aug–Sep 2026).                                                                                                                                                                                                                                                                |

## 3. Deep Dive: How WASIX Dynamic Linking Works — and Its Hidden Failure Modes

Because **DLL/dynamic linking & ABI boundaries** are core Lane 3 concerns, Wasmer's [Feb 2026 WASIX dynamic linking architecture](https://wasmer.io/posts/dynamic-linking-in-wasm-wasix) is an illuminating case study in retrofitting POSIX shared libraries onto WebAssembly's Harvard-style indirect-table model:

1. **Module ABI Layout (`dylink.0`)**:
   - Exported functions use normal Wasm exports; exported data (including thread-local storage) is exposed as globals pointing into linear memory.
   - Imports split across three namespaces: `env` (direct function calls), `GOT.func` (globals holding indices into the indirect function table for `call_indirect` function pointers), and `GOT.mem` (globals holding linear memory pointers).
   - Load-time `needed` libraries resolve via `/lib` or a `$ORIGIN` `RUNPATH`, with stub functions synthesized for circular or deferred bindings.
2. **Compilation Trade-Off (`wasixcc`)**:
   - Dynamic linking requires Position-Independent Code (`wasixcc -sWASM_EXCEPTIONS=yes -sPIC=yes -sMODULE_KIND=dynamic-main`). Even Wasmer's own `wasixcc` docs warn that **PIC incurs unnecessary overhead in Wasm and should be avoided unless `dlopen`/`dlsym` is strictly required**.
3. **Critical Multi-Threading Failure Mode (`M × N` Explosion & Syscall-Polled Barriers)**:
   - Because each WASIX thread owns its own Wasm store, an application with **`M` shared modules and `N` threads requires `M × N` module instances**.
   - When Thread A calls `dlopen` or `dlsym` and appends a new function pointer to the indirect function table, Wasmer broadcasts a **stop-the-world barrier** to synchronize table indices across all `N` threads.
   - **Operational Hazard**: Other threads only check the atomic barrier flag **when they invoke a syscall**. If Thread B is running a tight CPU-bound loop without syscalls while Thread A calls `dlopen`, **the entire application stalls until Thread B makes a syscall**.

## 4. Strategic Comparison: Wasmer 7 / WASIX vs. Wasmtime 48 LTS / Component Model

| Dimension                                   | Wasmer `7.x` + WASIX                                                                                                                     | Wasmtime `48` LTS + WASI `0.2`/`0.3` Component Model                                                                                |
| :------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------- |
| **Primary Design Goal**                     | Run unmodified POSIX/Python/PHP/C++ apps with `dlopen`, `posix_spawn`, threads, and sockets                                              | Standards-compliant, capability-safe multi-language plugin & serverless components                                                  |
| **Compiler Backends**                       | Singlepass (ultra-fast, now RISC-V + multi-value), Cranelift (+ `libunwind` exceptions), LLVM 21, V8, JSC                                | Cranelift JIT + AOT, Winch baseline compiler                                                                                        |
| **ABI & Composition Model**                 | Shared linear memory + `dylink.0` + `GOT.func`/`GOT.mem` + `libffi`                                                                      | Typed `WIT` interfaces, canonical ABI, zero shared linear memory between components                                                 |
| **Multi-Tenant Isolation & Ecosystem Risk** | WASIX is a non-standard WASI Preview 1 superset (vendor/ecosystem fragmentation risk; `M × N` + barrier hazards under threaded `dlopen`) | Bytecode Alliance reference standard; strong Spectre/fuel/epoch controls, no `fork`/`exec`, machine-verifiable `bindgen!` contracts |
| **Mobile / Edge Embedding**                 | Rust, C-API, Swift SDK (iOS/macOS), Wasmer Edge                                                                                          | First-class Rust (`wasmtime`), C-API, Extism, Hyperlight-Wasm double-sandbox                                                        |

## 5. Concrete Relevance to `Fleet`, `id`, `Roc`, and `Launchpad`

- **Keep Wasmtime 48 LTS + `WIT` (or Extism / Hyperlight-Wasm) as the Default Plugin Runtime for `Fleet` and `id`**: Untrusted plugins and `Roc` host extensions benefit from zero-shared-memory `WIT` boundaries, deterministic fuel metering, and Bytecode Alliance standards longevity without WASIX lock-in or stop-the-world `dlopen` stalls.
- **When Wasmer `7.x` + WASIX Actually Wins**: Only consider Wasmer 7/WASIX as a specialized escape hatch if `Fleet` or `Launchpad` ever needs to sandbox **unmodified legacy C/C++/Python native-extension workloads** (e.g., `numpy`/`ctypes`/PHP tools) without spinning up a full Linux container or Firecracker microVM—and even then, keep dynamic-linking workloads single-threaded or syscall-cooperative to avoid the `dlopen` barrier stall.
- **Compiler & ABI Takeaway for Our Own Toolchains**: Wasmer 7's selective optimization disabling for pathological giant LLVM functions (90s → 10s compile time) and Cranelift's unified `libunwind` exception path are practical patterns to track if `Roc` or our Rust/Wasm build pipelines hit LLVM compile-time cliffs on generated code.

## 6. Related Catalog Notes

- [Extism v1.12 to Wasmtime 48 LTS: Wasm Plugin Pools, Fuel, Helm 4, and Component Model Trade-Offs](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
- [Extism vs. Wasmtime `WIT` and Hyperlight-Wasm for `id`, `Fleet`, and `Roc` Plugins](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
- [Hyperlight-Wasm 0.2.0 Double-Sandbox vs. Bare Wasmtime for `Fleet` and `Roc` Plugins](./hyperlight-wasm-020-double-sandbox-vs-bare-wasmtime-for-fleet-and-roc-plugins-2026.md)
- [`patchelf` 0.19 to 0.19.3: `ldcache`, `PT_LOAD`, `DT_VERDEF`, and Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
- [Rust 1.101 (Dec 2026) Release Audit: Stabilizations, ABI, Cargo, and Migration](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [`sccache` 0.20.0 to 0.22.0: Rust Proc-Macro Caching, ThinLTO, Git Worktrees, and Cloudflare R2 / Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
