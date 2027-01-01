# Windows PE/COFF DLL Dynamic Linking: `DllMain` Loader Lock, Safe Search Order, Rust `raw-dylib` (RFC 2627/2951), and Zig `.def` ABI Boundaries for `id`, `fleet`, and `roc`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Series**: `research-library-lane3-b177-v1` (Refs #20785)
- **Date**: 2026-12-29
- **Status**: Living dynamic-linking & ABI boundary synthesis (companion to our Linux ELF `IFUNC`/`DT_RELR` and macOS Mach-O `dyld4`/`ld_prime` deep-dives)

## Executive Summary

Shipping Rust, Zig, and Roc native plugins or host extensions on Windows exposes a completely different dynamic-linking failure surface than Linux ELF (`ld.so`) or macOS Mach-O (`dyld4`). Three mechanics dominate production reliability and security on Windows PE/COFF:

1. **`DllMain` & the OS Loader Lock**: Windows holds a process-wide **loader lock** while running every DLL's `DllMain` (`DLL_PROCESS_ATTACH`, `DLL_THREAD_ATTACH`, `DLL_THREAD_DETACH`, `DLL_PROCESS_DETACH`). Calling `LoadLibrary`, spawning/joining threads, acquiring application locks, or touching Win32 subsystems inside `DllMain` causes classic lock-order inversions and process hangs—which is why static libraries like OpenBLAS even had to rename their static-link `DllMain` shim (`OpenBLASDllMain` in OpenBLAS 0.3.34) to avoid symbol collisions.
2. **DLL Search Order & Planted-DLL Defense**: Legacy `LoadLibrary("foo.dll")` falls back to the current working directory and `PATH`, enabling DLL hijacking. Modern Windows hosts must lock search scope at startup via `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)` + `AddDllDirectory(...)`, or pass explicit `LOAD_LIBRARY_SEARCH_*` flags via `LoadLibraryExW` (supported since Windows 8+).
3. **Import-Library-Free Linking (`#[link(kind = "raw-dylib")]` & Zig `.def`)**: Rust's stabilized **RFC 2627** (`#[link(kind = "raw-dylib")]`, `#[link_ordinal]`, `import_name_type`, `-Cdlltool`) and **RFC 2951** (`+verbatim` / `-verbatim` `.dll` suffix rules) let Rust binaries and PyO3 extensions link directly against Windows DLLs without needing Windows SDK `.lib` import libraries on disk—mirroring Zig 0.16/0.17's first-class `.def` import-library generation for cross-compilation from Linux/macOS Nix builders.

---

## 1. Cross-OS Dynamic Linking Comparison (ELF vs. Mach-O vs. PE/COFF)

| Dimension                     | Linux ELF (`ld.so`)                            | macOS Mach-O (`dyld4`)                       | Windows PE/COFF (`ntdll!Ldr*`)                                                                   |
| :---------------------------- | :--------------------------------------------- | :------------------------------------------- | :----------------------------------------------------------------------------------------------- |
| **Symbol Visibility Default** | Exported globally unless `-fvisibility=hidden` | Two-level namespace; explicit exports        | **Hidden by default**; must export via `__declspec(dllexport)` or `.def`                         |
| **Link-Time Input**           | `.so` directly                                 | `.dylib` or `.tbd` text stub                 | Import library (`.lib`/`.dll.a`), `.def`, or Rust `raw-dylib`                                    |
| **Init Hook Hazard**          | `.init_array` / `IFUNC` relocation cycles      | `+load` / `__attribute__((constructor))`     | **`DllMain` runs under global OS Loader Lock** (strict deadlock rules)                           |
| **Search-Order Defense**      | `$ORIGIN` `RUNPATH` + absolute `dlopen`        | `@rpath` / `@loader_path` + Hardened Runtime | `SetDefaultDllDirectories` + `AddDllDirectory` + `LOAD_LIBRARY_SEARCH_*`                         |
| **Heap / CRT Boundary**       | Single process `libc` (usually)                | Single `libSystem`                           | **Per-DLL CRT heaps possible** (`/MT` vs `/MD`); caller must free via exporting DLL's destructor |

---

## 2. `DllMain` Loader Lock & Per-DLL CRT Heap Hazards

### 2.1 Why `DllMain` Deadlocks Rust & Zig Plugins

Whenever a DLL is loaded (`DLL_PROCESS_ATTACH`), unloaded (`DLL_PROCESS_DETACH`), or any thread starts/exits (`DLL_THREAD_ATTACH`/`DLL_THREAD_DETACH`), `ntdll.dll` invokes `DllMain` while holding the process-wide **loader lock**:

- **Forbidden inside `DllMain`**: Calling `LoadLibrary`/`FreeLibrary`, spawning or joining OS threads (including initializing a Tokio/Rayon runtime), waiting on synchronization primitives that another thread might hold while calling `LoadLibrary`, or invoking higher-level Win32/COM/registry APIs.
- **Rust & Zig Mitigation**:
  - Never run non-trivial initialization in `DllMain` or `.CRT$XCU` static initializers inside a `cdylib`. Expose an explicit `extern "C" fn plugin_init(...) -> i32` / `plugin_shutdown()` lifecycle pair called _after_ `LoadLibraryExW` returns.
  - If a pure-C/Zig/Rust plugin does not need thread-attach notifications, call `DisableThreadLibraryCalls(hinst)` on `DLL_PROCESS_ATTACH` to eliminate `DLL_THREAD_ATTACH`/`DLL_THREAD_DETACH` loader-lock traffic on worker-heavy `id`/`fleet` processes (note: unsafe if the DLL statically links a CRT that relies on thread-attach TLS setup).
  - Beware static-link `DllMain` collisions: as seen in OpenBLAS 0.3.34 (which renamed its static-link `DllMain` copy to `OpenBLASDllMain`), vendoring C libraries into a Windows `cdylib` can silently collide with host or runtime entrypoints.

### 2.2 Cross-DLL Allocator Ownership

Because Windows DLLs can each link different CRT flavors (`/MT` static UCRT vs. `/MD` dynamic UCRT) or custom allocators (`mimalloc`, `jemalloc`, Zig `GeneralPurposeAllocator`), **memory allocated inside a DLL MUST be freed by a destructor exported from that same DLL** (e.g., Arrow C Data Interface's `release` callback or Roc's host-owned allocation callbacks). Passing a raw pointer across a DLL boundary for the host to `free()` causes silent heap corruption on Windows even when it appears to work on Linux.

---

## 3. Hardening DLL Search Order Against Hijacking

Default Windows DLL resolution checks the application directory, System32, Windows directory, and—if `SafeDllSearchMode` is disabled or via legacy `LoadLibrary` calls—the current working directory and `PATH`. For `id`, `launchpad`, and `roc` plugin hosts:

1. **Lock Process Search Scope Early**: Call `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)` during host startup (before loading any plugins) and register any trusted plugin directory explicitly with `AddDllDirectory`.
2. **Use Explicit Flags in `LoadLibraryExW`**: When loading a plugin by absolute path (e.g., via `libloading` / `dlopen2`), pass `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` so the plugin's sibling dependencies resolve from the plugin's own folder without falling back to CWD or untrusted `PATH` entries.
3. **Avoid Unqualified `LoadLibraryA/W` Calls**: Never pass a bare filename like `"roc_host.dll"` to `LoadLibraryW` without restricting search flags.

---

## 4. Rust `#[link(kind = "raw-dylib")]` (RFC 2627 / RFC 2951) & Zig `.def` Import Libraries

Historically, linking Rust or Zig code against Windows system or third-party DLLs required pre-built `.lib` / `.dll.a` import libraries from the Windows SDK or MinGW sysroot—a major friction point for Linux/Nix cross-compilation.

### 4.1 Rust `raw-dylib` Mechanics (Stabilized Across x86_64, aarch64, x86)

- **Synthesizing Import Tables Directly**: `#[link(name = "exporter", kind = "raw-dylib")]` instructs `rustc` to generate the Windows import descriptors directly without requiring a `.lib` file on disk (used extensively by `windows-rs`/`windows-targets`, `rustc` itself, and `pyo3` 0.28+ on Windows).
- **Companion Attributes & Flags**:
  - `#[link_ordinal(N)]`: Imports a symbol strictly by PE ordinal when a DLL omits export names.
  - `import_name_type = "decorated" | "undecorated" | "noprefix"`: Controls x86 `stdcall`/`fastcall` symbol decoration (`@N` / leading `_`) for 32-bit Windows targets; on 64-bit (`x86_64`/`aarch64`) Windows, calling conventions are unified and undecorated.
  - **RFC 2951 `+verbatim` / `-verbatim`**: By default (`-verbatim`), `raw-dylib` automatically appends `.dll` to `name`; use `+verbatim` when targeting non-`.dll` extensions (e.g., `.drv`, `.cpl`, or versioned plugin filenames).
  - **`-Cdlltool`**: On `windows-gnu` targets, controls which `dlltool` executable `rustc` invokes to synthesize import libraries for `raw-dylib` (inferred automatically from host/target if omitted; `windows-msvc` / `gnullvm` handle synthesis natively via LLVM/COFF).

### 4.2 Zig `.def` Import Libraries & Cross-Compilation Synergy

- Zig 0.16/0.17 supports generating Windows `.lib` import libraries directly from `.def` module-definition files during cross-compilation without requiring MSVC `lib.exe` or a Windows SDK—making `zig cc` + `.def` an ideal complement to Rust `raw-dylib` when building Roc platforms or C-ABI host shims from Linux Nix builders.

---

## 5. Concrete Recommendations for `developing-today/code` (`id`, `fleet`, `roc`)

1. **Enforce Zero-Work `DllMain` Across All Windows `cdylib` Targets**: Document and lint that Rust/Zig/Roc plugins for `id` and ROC Arcade never spawn threads, initialize async runtimes, or load secondary DLLs inside `DllMain`; route all setup through explicit post-load `extern "C"` init/teardown symbols.
2. **Adopt `SetDefaultDllDirectories` + `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` in Windows Hosts**: Pair our existing `libloading` / `dlopen2` guardrails with explicit Windows search-order lockdown so user-opened workspaces or downloaded cartridges in CWD cannot hijack system or runtime DLLs.
3. **Prefer `raw-dylib` & `.def` Generation in Linux/Nix Cross-CI**: Use `#[link(kind = "raw-dylib")]` (via `windows-targets` / `pyo3` / custom FFI blocks) and Zig `.def` import libraries to shrink Windows SDK sysroot dependencies in `cargo-xwin` and Nix cross-builds.
4. **Mandate Exporter-Owned Destructors Across Every DLL Boundary**: Never free cross-DLL allocations on the caller side; enforce opaque handles + explicit `*_free` callbacks (matching Arrow C Data Interface and `libghostty-vt` patterns) in every Rust/Zig/Roc Windows ABI contract.

---

## 6. Related Research in This Catalog

- [macOS Mach-O `dyld4`, `ld_prime`, Chained Fixups, Hardened Runtime & Rust/Zig `cdylib` ABI](./macos-macho-dyld4-ld-prime-chained-fixups-hardened-runtime-dlopen-and-rust-zig-cdylib-abi-boundaries-for-id-fleet-and-roc-2026.md)
- [ELF `IFUNC`, Relocation-Time Execution, `DT_RELR` & Safe CPU Dispatch for `id`, `fleet`, and `roc`](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)
- [Rust Dynamic Library Loading (`libloading` 0.9.1, `dlopen2`, `dlopen-rs`) & Search-Order Hardening](./rust-dynamic-library-loading-2025-2026-libloading-091-dlopen2-090-dlopen-rs-090-search-order-hardening-and-ffi-abi-guardrails-for-id-fleet-and-roc-2026.md)
- [Windows PE/COFF Fast Linking: `lld-link` vs. MSVC `link.exe` & ARM64EC](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
- [ARM64EC & ARM64X Rust DLL ABI, FLS & LLVM 22.1](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)
- [PyO3 0.28–0.30.1: Windows `raw-dylib` Linking & Free-Threaded Python 3.15](./pyo3-028-to-0301-2026-windows-raw-dylib-linking-free-threaded-python-315-abi3-soundness-and-rustsec-fixes-2026.md)
- [`cargo-xwin` 0.21–0.24.2: Rust Windows MSVC Cross-Compilation vs. `cargo-zigbuild`](./cargo-xwin-021-to-0242-2026-rust-windows-msvc-cross-compilation-clang-cl-sysroot-cmake-ninja-and-vs-cargo-zigbuild-for-developing-today-code-2026.md)
- [Zig 0.16.0: `std.Io`, New ELF Linker, and DLL `.def` Import Libraries](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)

## 7. Primary Sources

- [Rust Tracking Issue #58713: RFC 2627 `#[link(kind="raw-dylib")]`, `#[link_ordinal]`, `import_name_type` & `-Cdlltool`](https://github.com/rust-lang/rust/issues/58713)
- [The Rust RFC Book: RFC 2951 Native Link Modifiers (`+verbatim` / `-verbatim` & `raw-dylib` `.dll` Suffixes)](https://rust-lang.github.io/rfcs/2951-native-link-modifiers.html)
- [The `rustc` Book: Codegen Options (`-Cdlltool` for `windows-gnu` `raw-dylib`)](https://doc.rust-lang.org/rustc/codegen-options/index.html?search=metadata)
- [How Windows DLL Name Resolution Works: Search Order, SxS, `SetDefaultDllDirectories` & `DllMain` Loader Lock (Mar 2026)](https://comcomponent.com/en/blog/2026/03/24/002-windows-dll-name-resolution/)
- [OpenBLAS Releases (Static-Link `OpenBLASDllMain` Rename & Windows ARM64/x64 DLL Packaging)](https://github.com/OpenMathLib/OpenBLAS/releases)
