# ELF Version Scripts, Single-Entrypoint VTables & Plugin ABI Isolation for Roc and `id`

- **Slug**: `elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Status**: `r2` (promoted primary-source architecture & CI gate specification)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation (2026)](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
  - [PatchELF 0.19 to 0.19.3 (Jun–Oct 2026): ld.cache, PT_LOAD, DT_VERDEF & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Zig 0.16 to 0.17 (Oct 2026): std.Io, Evented Type Resolution, zig pkg & ELF Linker](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)

## 1. Executive Summary

Dynamic native plugins (`.so` / `.dylib` / `.dll`) fail in production for two recurring reasons: **ELF symbol interposition collisions** (where a plugin's bundled OpenSSL/SQLite/Rust-std symbols silently resolve against the host's copy, or vice versa) and **non-portable loader hacks** (`dlmopen`, `RTLD_DEEPBIND`). On Linux/glibc, `dlmopen(LM_ID_NEWLM, ...)` is GNU-specific, hard-capped at **16 namespaces**, and crashes with `SIGSEGV` if any object loaded inside a non-initial namespace calls `dlopen(..., RTLD_GLOBAL)` ([`dlopen(3)` — Linux Manual Page](https://man7.org/linux/man-pages/man3/dlopen.3.html), [`dlmopen(3)` Manual Page](https://man.archlinux.org/man/dlmopen.3.en)). Meanwhile, passing a custom GNU `--version-script` to a Rust `cdylib` collides with `rustc`'s auto-generated internal version script on GNU `ld` ([Rust Users: Linker Version Scripts in `cdylib`](https://users.rust-lang.org/t/how-to-use-linker-version-scripts-in-rust-1-54/64033)).

For **Roc platforms** and **`id`/`Fleet` extensions**, the clean two-tier architecture is:

1. **Trusted native plugins**: Export **exactly one versioned C entrypoint symbol** (`<host>_plugin_abi_v1`) from a Rust `cdylib` (letting `rustc` RFC 1510 hide all internal symbols automatically without fighting GNU `ld`), load strictly via POSIX `dlopen(..., RTLD_NOW | RTLD_LOCAL)`, require explicit allocator callbacks in the returned vtable, and enforce a CI dynamic-symbol gate (`nm -D --defined-only` / `readelf --dyn-syms`).
2. **Untrusted third-party plugins**: Do **not** use ELF `.so` isolation at all—mandate the **WASI Component Model (`Wasmtime`, WASI 0.2 / Preview 2 + WIT)** as the memory- and capability-isolated execution boundary ([Wasmtime ADR 0006](https://github.com/arbsec/arbitraitor/blob/main/docs/adr/0006-wasmtime-component-model-plugins.md), [Zylos Wasm Sandboxing Analysis (2026)](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)).

## 2. Architecture, History & Evolution

### 2.1 Why `dlmopen` & `RTLD_DEEPBIND` Fail as Portable Plugin Boundaries

- **`dlmopen` (GNU extension)**: Creates an empty linker namespace (`LM_ID_NEWLM`) so libraries load isolated copies of dependencies, but glibc caps active namespaces at **16**, requires every transitive dependency to be linked explicitly (no fallback to host symbols), breaks sanitizers/profilers, and suffers from documented `SIGSEGV` bugs when `RTLD_GLOBAL` is invoked from a secondary namespace ([`dlopen(3)`](https://man7.org/linux/man-pages/man3/dlopen.3.html), [`dlmopen(3)`](https://man.archlinux.org/man/dlmopen.3.en)). It does not exist on musl libc, macOS, Android Bionic, or Windows.
- **`RTLD_DEEPBIND` (Solaris/glibc extension)**: Places the shared object's own lookup scope ahead of global scope (`glibc 2.3.4+`), but breaks C++ ODR/RTTI singletons, allocator interposition (`jemalloc`/`mimalloc`), and sanitizer hooks, and is unavailable on musl and macOS.
- **`RTLD_NOW | RTLD_LOCAL` (POSIX.1-2008)**: Resolves all undefined symbols eagerly before `dlopen` returns (catching missing symbols immediately rather than crashing mid-request) and keeps the plugin's defined symbols invisible to subsequently loaded plugins ([`dlopen(3)`](https://man7.org/linux/man-pages/man3/dlopen.3.html)).

### 2.2 Rust `cdylib` Symbol Visibility & Linker Version-Script Friction

Under **Rust RFC 1510 (`cdylib`)**, `rustc` statically links Rust dependencies, enables LTO, strips crate metadata, and passes an auto-generated version script to the linker so **only** `#[no_mangle] pub extern "C"` symbols are exported ([Rust RFC 1510 — `cdylib`](https://rust-lang.github.io/rfcs/1510-cdylib.html)).

Trying to layer a hand-written ELF `DT_VERDEF` version script (`-Wl,--version-script=foo.map`) on top of a `cdylib` hits a well-known toolchain snag: **GNU `ld` rejects multiple version scripts**, while `lld` accepts multiple scripts but lets `rustc`'s generated script take precedence over version nodes unless you apply `--defsym` or `global_asm!(".symver ...")` workarounds that interact poorly with LTO ([Rust Users: Linker Version Scripts](https://users.rust-lang.org/t/how-to-use-linker-version-scripts-in-rust-1-54/64033), [Rust Internals: Symbol Versioning with `#[export_name]` (Oct 2025)](https://internals.rust-lang.org/t/support-symbol-versioning-with-export-name/23626)).

**Design implication**: Encoding the ABI major version directly into the **single exported C entrypoint name** (`roc_platform_abi_v1`, `id_plugin_abi_v1`) achieves clean ABI evolution and zero symbol pollution across GNU `ld`, `lld`, macOS `ld64`, Android NDK, and Windows MSVC—without needing custom linker version scripts.

## 3. Two-Tier Plugin Isolation Matrix

| Dimension                  | Tier 1: Trusted Native (`cdylib` VTable)                                                     | Tier 2: Untrusted 3rd-Party (WASI Component Model)                          | Rejected: `dlmopen` / `RTLD_DEEPBIND`              |
| -------------------------- | -------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------- |
| **Security Isolation**     | None (shared address space; plugin compromise = host compromise)                             | Linear memory bounds-checked, zero shared memory, capability-gated WASI 0.2 | Pseudo-isolation only; same process memory         |
| **ABI Contract**           | Single `#[no_mangle] pub extern "C" fn <host>_plugin_abi_v1()` returning `#[repr(C)]` vtable | Machine-verifiable **WIT** interfaces via `wasmtime::component::bindgen!`   | Fragile ELF symbol tables & GNU-only flags         |
| **Memory Ownership**       | Explicit `alloc`/`free` function pointers in vtable (module frees its own allocations)       | Canonical ABI copies/borrows across linear memory boundaries                | Prone to cross-allocator heap corruption           |
| **Performance & Overhead** | Native 1.0x speed, ~0 startup overhead                                                       | ~`0.5x–0.9x` native compute, ~`3 ms` cold start, ~`15 MB` runtime footprint | Hard 16-namespace cap, duplicate libc/TLS overhead |
| **Portability**            | Linux (glibc/musl), macOS, Android, Windows                                                  | Identical `.wasm` component on Linux, macOS, Windows, Android, Browser      | glibc Linux only                                   |

## 4. Concrete CI Dynamic-Symbol Hygiene Gate & VTable Rules

### 4.1 Mandatory Native VTable Rules

1. **Exact single export**: Every trusted plugin `.so` exports only `<host>_plugin_abi_v1` (returning a `#[repr(C)]` struct starting with `abi_version: u32`, `struct_size: usize`, and function pointers).
2. **Symmetric ownership**: Any buffer allocated by the plugin carries a matching `free_buf(ptr, len)` callback in the vtable; neither host nor plugin ever calls `free()` on memory allocated by the other side.
3. **Strict loader flags**: Host calls `dlopen(path, RTLD_NOW | RTLD_LOCAL)` and rejects any plugin whose `abi_version` or `struct_size` fails validation.

### 4.2 Automated CI Gate Commands

Every Linux `.so` built in CI must pass a lightweight check script:

- **Exported defined symbol count check**: `nm -D --defined-only libplugin.so | awk '$2 ~ /^[TW]$/ {print $3}'` must match **only** the allowlisted `<host>_plugin_abi_v1` symbol (failing CI if any accidental `#[no_mangle]`, C dependency, or `rust_eh_personality` leaks globally).
- **Dynamic symbol & version inspection**: `readelf --dyn-syms --version-info libplugin.so` verifies no unexpected `DT_VERDEF` drift or `UND` references to unpinned host-private libraries.
- **No `RPATH` / `RUNPATH` leakage**: Verify with `readelf -d libplugin.so` (paired with Nix/PatchELF hygiene) that build-machine `/tmp` or `/home` paths are absent.

### 4.3 Answering the Open Question: WASI Component Model (`Wasmtime`) for Untrusted Plugins

Evaluating **Wasmtime + WASI Preview 2 (`0.2`) Component Model** confirms it is the right mandatory boundary for untrusted third-party plugins ([Wasmtime ADR 0006](https://github.com/arbsec/arbitraitor/blob/main/docs/adr/0006-wasmtime-component-model-plugins.md), [Zylos Wasm Sandboxing Analysis](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/), [Wasmtime Tutorial](https://wasmruntime.com/en/tutorials/wasmtime)):

- **Memory & capability safety**: Each plugin executes in its own bounds-checked linear memory with zero access to host pointers, no `fork`/`exec`, fuel-based infinite-loop metering, and explicit per-world WIT capabilities (e.g., scoped directory handle, allowlisted `wasi:http` only).
- **High-concurrency reuse**: Sharing one precompiled `Engine` + `Module` while instantiating a fresh `Store` + `Instance` per untrusted call achieves ~`3 ms` cold starts with complete state isolation.
- **Residual risk**: Logical Wasm isolation does not stop hardware speculative-execution side channels (Spectre); high-security multi-tenant execution on `Fleet` should still layer Wasmtime inside containers/microVMs and coarsen timer resolution ([Zylos Wasm Sandboxing Analysis](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)).

## 5. Evidence Classification

- **Verified Facts**:
  - `dlopen(3)`/`dlmopen(3)` documents that `dlmopen()` is GNU-only with a maximum of 16 namespaces in glibc, `RTLD_DEEPBIND` is Solaris/glibc-derived, `RTLD_NOW | RTLD_LOCAL` is POSIX.1-2008, and calling `dlopen(..., RTLD_GLOBAL)` from a non-initial `dlmopen` namespace causes `SIGSEGV` ([`dlopen(3)`](https://man7.org/linux/man-pages/man3/dlopen.3.html), [`dlmopen(3)`](https://man.archlinux.org/man/dlmopen.3.en)).
  - Rust RFC 1510 (`cdylib`) statically links Rust dependencies, hides non-exported Rust symbols via compiler-managed linker visibility, and supports LTO ([Rust RFC 1510](https://rust-lang.github.io/rfcs/1510-cdylib.html)).
  - GNU `ld` does not accept multiple `--version-script` arguments, causing conflicts when user version scripts are combined with `rustc`'s auto-generated `cdylib` version script ([Rust Users](https://users.rust-lang.org/t/how-to-use-linker-version-scripts-in-rust-1-54/64033), [Rust Internals](https://internals.rust-lang.org/t/support-symbol-versioning-with-export-name/23626)).
  - Wasmtime supports WASI `0.2` (Preview 2) and the Component Model with WIT `bindgen!`, linear-memory bounds checks, and fuel-based execution metering ([Zylos Wasm Sandboxing Analysis](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/), [Wasmtime Tutorial](https://wasmruntime.com/en/tutorials/wasmtime)).
- **Vendor / Upstream Claims**:
  - Published Wasmtime analyses report ~`3 ms` cold start, ~`15 MB` memory footprint (~`30 MB+` binary size for full Wasmtime vs. WAMR for constrained IoT), and `0.5x–0.9x` native compute performance ([Zylos Wasm Sandboxing Analysis](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/), [Wasmtime Tutorial](https://wasmruntime.com/en/tutorials/wasmtime)).
- **Speculation / Open Engineering Questions**:
  - Exact FFI overhead of passing high-frequency frame/AST payloads across WIT Component Model boundaries vs. trusted `cdylib` vtables in `id` and `Roc` needs workload-specific microbenchmarks.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Roc`**: Standardizes trusted Roc native host/platform plugins on a single-export `cdylib` vtable (`roc_platform_abi_v1`) loaded with `RTLD_NOW | RTLD_LOCAL` plus an automated `nm -D` CI gate, eliminating GNU `ld` version-script collisions and allocator mismatches.
- **`id` & `Super`**: Uses Wasmtime Component Model (WIT + WASI 0.2) as the mandatory sandbox for third-party document transformers, lenses, and UI extensions so an untrusted plugin can never corrupt `id`'s core store or read arbitrary files.
- **`Launchpad`**: Reuses the exact same WIT Component Model plugins across server-side Rust (`Wasmtime`) and browser/edge hosts without maintaining separate native `.so` binaries per OS/arch.
- **`Fleet`**: Layers Wasmtime executors inside Talos/Tetragon-hardened containers for multi-tenant background jobs, avoiding `dlmopen`'s 16-namespace ceiling and `SIGSEGV` hazards.

## 7. Primary Citations & Cross-Links

- [`dlopen(3)` — Linux Manual Page (man7.org)](https://man7.org/linux/man-pages/man3/dlopen.3.html)
- [`dlmopen(3)` — Arch Linux Manual Pages](https://man.archlinux.org/man/dlmopen.3.en)
- [Rust RFC 1510: `cdylib` Crate Type](https://rust-lang.github.io/rfcs/1510-cdylib.html)
- [How to Use Linker Version Scripts in Rust `cdylib` — Rust Users](https://users.rust-lang.org/t/how-to-use-linker-version-scripts-in-rust-1-54/64033)
- [Support Symbol Versioning with `#[export_name]` — Rust Internals (Oct 2025)](https://internals.rust-lang.org/t/support-symbol-versioning-with-export-name/23626)
- [ADR 0006: Wasmtime Component Model Plugins — GitHub](https://github.com/arbsec/arbitraitor/blob/main/docs/adr/0006-wasmtime-component-model-plugins.md)
- [WebAssembly Sandboxing for Runtime Isolation — Zylos (Mar 2026)](https://zylos.ai/research/2026-03-12-wasm-sandboxing-ai-agent-runtime-isolation/)
- [Wasmtime In-Depth Tutorial — wasmRuntime.com](https://wasmruntime.com/en/tutorials/wasmtime)
- Related catalog entries:
  - [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation (2026)](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
  - [PatchELF 0.19 to 0.19.3 (Jun–Oct 2026)](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Zig 0.16 to 0.17 (Oct 2026)](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)
