# ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation (2026)

- **Slug**: `elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: ELF Version Scripts & Plugin ABI Isolation for Roc and id](./elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter.md)
  - [PatchELF 0.19 to 0.19.3 (Jun–Oct 2026): ld.cache, PT_LOAD, DT_VERDEF & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Zig 0.16 to 0.17 (Oct 2026): std.Io, Evented Type Resolution, zig pkg & ELF Linker](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)

## Executive Summary

When a native host binary (such as a **Roc platform**, a **Rust `id`/`Fleet` plugin host**, or a **Zig extension loader**) loads multiple third-party `.so` plugins into one Linux address space, ELF's flat default symbol namespace causes silent interposition bugs, ODR/allocator collisions, and ABI drift. Linux provides two complementary mechanisms—**ELF GNU Symbol Versioning (`DT_VERDEF` / `DT_VERNEED` / `SHT_GNU_versym`)** and **dynamic linker isolation (`RTLD_LOCAL`, `RTLD_DEEPBIND`, and glibc's `dlmopen`)**—but each carries sharp operational limits:

1. **ELF Symbol Versioning (`DT_VERDEF` / `DT_VERNEED`)**: Encodes per-symbol version indices (`SHT_GNU_versym`) alongside `Elfxx_Verdef` (`DT_VERDEF`) and `Elfxx_Verneed` (`DT_VERNEED`) tables, enabling backward-compatible multi-version ABIs and strict export hiding via `--version-script` ([MaskRay: All About Symbol Versioning](https://maskray.me/blog/all-about-symbol-versioning), [LSB/glibc ELF Symbol Versioning Spec](https://www.debian.org/Lists-Archives/lsb-spec-9912/msg00017.html)).
2. **`rustc` `cdylib` Version-Script Collision**: `rustc` automatically emits its own temporary `--version-script` for `cdylib` crates (which cleanly hides static C dependency symbols such as UCX), **but** GNU BFD `ld` and `gold` cannot merge multiple `--version-script` arguments—blocking naive `cargo:rustc-cdylib-link-arg=-Wl,--version-script=...` unless coordinated carefully ([Rust Internals #23626](https://internals.rust-lang.org/t/support-symbol-versioning-with-export-name/23626), [humprog.org](https://www.humprog.org/~stephen/blog/devel/), [velo RDMA design](https://github.com/ai-dynamo/velo/blob/main/docs/src/development/rdma-design.md)).
3. **`dlmopen(LM_ID_NEWLM, ...)` Is Not a General Plugin Sandbox**: While glibc `dlmopen` creates isolated link-map namespaces, glibc hard-caps the process at **16 namespaces (`DL_NNS`)**, rejects `RTLD_GLOBAL` (error since glibc 2.24; `dlopen(..., RTLD_GLOBAL)` from a non-base namespace can `SIGSEGV`), duplicates `libc`/`libpthread`/allocator state, triggers **static TLS exhaustion and TLS crashes**, and does **not exist on musl** ([dlopen(3) man7](https://man7.org/linux/man-pages/man3/dlopen.3.html), [Basis Robotics dlmopen postmortem](https://basisrobotics.tech/2025/05/26/python/), [Decoupling the Unix Dynamic Linker from the C Library, arXiv Dec 2026](https://arxiv.org/html/2612.23815v1)).

## Architecture & Evolution

### ELF GNU Symbol Versioning Internals

Three ELF sections/dynamic tags implement GNU symbol versioning (also parsed by `zig/lib/std/elf.zig` and Android Bionic's dynamic linker) ([LSB Spec](https://www.debian.org/Lists-Archives/lsb-spec-9912/msg00017.html), [MaskRay](https://maskray.me/blog/all-about-symbol-versioning), [zig/lib/std/elf.zig](https://github.com/ziglang/zig/blob/master/lib/std/elf.zig)):

- **`.gnu.version_d` (`SHT_GNU_verdef`, `DT_VERDEF` / `DT_VERDEFNUM`)**: Defines the versions exported by a DSO (`Elfxx_Verdef` + `Elfxx_Verdaux` predecessor chains; `VER_FLG_BASE` marks the file's own base version).
- **`.gnu.version_r` (`SHT_GNU_verneed`, `DT_VERNEED` / `DT_VERNEEDNUM`)**: Records version strings required from each `DT_NEEDED` dependency.
- **`.gnu.version` (`SHT_GNU_versym`)**: Parallel 16-bit array indexed 1-to-1 with `DT_SYMTAB`. Values `0` (`VER_NDX_LOCAL`) and `1` (`VER_NDX_GLOBAL`) are reserved; bit 15 (`0x8000`, `VERSYM_HIDDEN`) hides non-default historical versions (`foo@VER1`) from new links while keeping `foo@@VER2` as the default.

### `dlopen` Isolation Flags vs. `dlmopen` Namespaces

- **`RTLD_LOCAL` (default)**: Symbols loaded by the plugin are not added to the global search scope for subsequently loaded plugins, preventing plugin-A from accidentally interposing plugin-B. However, symbols in the _host_ or any `RTLD_GLOBAL` library still interpose the plugin.
- **`RTLD_DEEPBIND` (Solaris/glibc extension)**: Tells the dynamic linker to search the plugin's own symbol table _before_ the global scope. Useful for hiding vendored C libraries, **but** breaks C++ `type_info`/exception catching across boundaries, breaks global allocator interposition (`LD_PRELOAD`), and is not supported on musl. (Notably, PHP 8's 2026 changelog explicitly warns _"Do not use RTLD_DEEPBIND if dlmopen is available"_ due to interop quirks; [PHP 8 ChangeLog](https://www.php.net/ChangeLog-8)).
- **`dlmopen(LM_ID_NEWLM, path, flags)` (glibc 2.3.4+)**: Loads a DSO and its entire dependency graph into a fresh link-map namespace. Because the Unix dynamic linker is tightly coupled to `libc` for `dlopen`, TLS layout, `atexit`, and `fork` handlers—a coupling analyzed in detail in the December 2026 paper _"Decoupling the Unix Dynamic Linker from the C Library"_ ([arXiv:2612.23815v1](https://arxiv.org/html/2612.23815v1))—creating a new namespace loads a _second copy_ of `libc` and allocates separate dynamic TLS blocks, colliding with initial-exec (`IE`) static TLS slots.

## Design Trade-Offs

| Isolation Strategy                                                          | Portable (glibc + musl + macOS) | Max Plugins                 | Allocator / TLS Safety                            | Best Use Case                                                       |
| --------------------------------------------------------------------------- | ------------------------------- | --------------------------- | ------------------------------------------------- | ------------------------------------------------------------------- |
| `RTLD_LOCAL` + hidden visibility (`-fvisibility=hidden` / `rustc` `cdylib`) | Yes (POSIX)                     | Unlimited                   | Safe (shared libc/TLS)                            | Standard C-ABI plugins (Roc platforms, `id` native extensions)      |
| Version Script (`DT_VERDEF`) + `-Wl,-Bsymbolic`                             | ELF (glibc/Bionic/musl)         | Unlimited                   | Safe if allocators stay inside boundary           | Stable versioned C-ABI shared libraries (`libfoo.so.1`)             |
| `RTLD_LOCAL \| RTLD_DEEPBIND`                                               | glibc only                      | Unlimited                   | Breaks `LD_PRELOAD` allocators & C++ RTTI         | Legacy C plugins with conflicting vendored deps                     |
| `dlmopen(LM_ID_NEWLM, ...)`                                                 | glibc only                      | **Hard cap: 16 (`DL_NNS`)** | Fragile (duplicate `libc`, static TLS exhaustion) | Last-resort multi-interpreter hosting (e.g., multiple CPython GILs) |
| Wasm Component Model (WASI) / Out-of-Process IPC                            | Yes (all OSes)                  | Unlimited                   | Complete memory & fault isolation                 | Untrusted or multi-language plugins                                 |

## Failure Modes & Mitigations

1. **glibc 16-Namespace Hard Ceiling**: Calling `dlmopen(LM_ID_NEWLM, ...)` more than 15 times (1 base + 15 new) fails outright with no runtime flag to raise `DL_NNS` ([dlopen(3)](https://man7.org/linux/man-pages/man3/dlopen.3.html)). Never design a plugin architecture assuming one `dlmopen` namespace per plugin.
2. **Static TLS & `musl` `cdylib` Crashes**: Rust `libstd` on `musl` uses TLS extensively (`rust#149371` documented `rustc` proc-macro `SIGSEGV` under musl `cdylib` linking) ([rust#149371](https://github.com/rust-lang/rust/issues/149371)), and `dlmopen` namespaces frequently crash on `initial-exec` TLS or `pthread` key mismatches ([Basis Robotics](https://basisrobotics.tech/2025/05/26/python/)).
3. **`RTLD_GLOBAL` Crash Inside Non-Base Namespaces**: Per `dlopen(3)` BUGS, `dlmopen(..., RTLD_GLOBAL)` returns an error, and calling `dlopen(..., RTLD_GLOBAL)` from inside a library loaded via `dlmopen` causes `SIGSEGV` ([dlopen(3)](https://man7.org/linux/man-pages/man3/dlopen.3.html)).
4. **Duplicate Version-Script Linker Errors in Rust**: Because `rustc` passes its own `--version-script` for `cdylib` exports, adding a second `-Wl,--version-script=...` fails on GNU `ld` and `gold` (`ld.lld` is more permissive, creating linker-dependent builds) ([humprog.org](https://www.humprog.org/~stephen/blog/devel/)). Prefer a single narrow `extern "C"` vtable entry point (`roc_plugin_init_v1` / `id_plugin_abi_v1`) so `rustc`'s generated version script hides all internal symbols automatically.

## Relevance to `developing-today/code` (`id`, `Roc`, `Fleet`, Nix)

- **Roc Platforms & `id` Native Plugins**: Avoid `dlmopen` entirely. Export **one versioned C-ABI entrypoint symbol** (`#[no_mangle] pub extern "C" fn <name>_abi_v1() -> *const VTable`) from a `cdylib` (Rust) or shared library (Zig with explicit export list), load with `RTLD_NOW | RTLD_LOCAL`, and enforce a CI `nm -D --defined-only` / `readelf --dyn-syms` audit guaranteeing zero leaked internal/dependency symbols.
- **Allocator Boundaries**: Never `free()` memory across a `.so` boundary unless the vtable explicitly passes the owning allocator's `alloc`/`dealloc` function pointers (matching our `mimalloc` `MI_ENV_PREFIX` and `Windows ARM64EC` DLL findings).
- **Untrusted / Many-Plugin Isolation**: When isolation beyond `RTLD_LOCAL` is required (e.g., user-supplied `id` or `ROC Arcade` extensions), use **Wasm Components (WASI)** or **separate-process IPC** rather than `dlmopen` or `RTLD_DEEPBIND`.

## Epistemic Classification

- **Verified Facts**: ELF `SHT_GNU_verdef`/`SHT_GNU_verneed`/`SHT_GNU_versym` layout, glibc's 16-namespace `dlmopen` limit and `RTLD_GLOBAL` `SIGSEGV` bug (`dlopen(3)`), `rustc` auto-generated `cdylib` version scripts hiding static C deps, GNU `ld`/`gold` inability to merge multiple version scripts, and arXiv `2612.23815v1` (Dec 16, 2026) analysis of loader-libc TLS/dlopen coupling.
- **Vendor / Community Experience**: Basis Robotics' May 2025 `dlmopen` multi-Python-interpreter postmortem and PHP 8's 2026 `RTLD_DEEPBIND` vs. `dlmopen` changelog guidance.
- **Speculation / Open Questions**: Whether Rust will stabilize native `#[export_name]` / attribute-based ELF symbol versioning (discussed in Rust Internals `#23626`) without colliding with `rustc`'s auto-generated `cdylib` version script.

## Primary Citations

- [dlopen(3) — Linux Manual Page (man7.org)](https://man7.org/linux/man-pages/man3/dlopen.3.html)
- [All About Symbol Versioning — MaskRay](https://maskray.me/blog/all-about-symbol-versioning)
- [ELF Symbol Versioning with glibc 2.1 and Later — LSB / Debian](https://www.debian.org/Lists-Archives/lsb-spec-9912/msg00017.html)
- [Decoupling the Unix Dynamic Linker from the C Library — arXiv:2612.23815v1 (Dec 2026)](https://arxiv.org/html/2612.23815v1)
- [Single Process, Multiple Interpreters, No GIL Contention (`dlmopen` Postmortem) — Basis Robotics](https://basisrobotics.tech/2025/05/26/python/)
- [Support Symbol Versioning with `#[export_name]` — Rust Internals](https://internals.rust-lang.org/t/support-symbol-versioning-with-export-name/23626)
- [Rambles Around Computer Science (Rust `cdylib` Version Scripts) — humprog.org](https://www.humprog.org/~stephen/blog/devel/)
- [rustc SIGSEGVs on musl host with cdylib TLS (`rust#149371`) — GitHub](https://github.com/rust-lang/rust/issues/149371)
- [PHP 8 ChangeLog (`RTLD_DEEPBIND` / `dlmopen`) — php.net](https://www.php.net/ChangeLog-8)
- [zig/lib/std/elf.zig (`GNU_VERNEED` / `GNU_VERSYM`) — GitHub](https://github.com/ziglang/zig/blob/master/lib/std/elf.zig)
