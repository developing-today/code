# `libloading` (`0.9.0`–`0.9.1`, Nov 2025 – Nov 2026): `no_std`, `AsFilename`, Zero-Alloc `c"symbol"` Lookups, Windows NUL Fix, `musl` `-ldl` Drop, and vs. `dlopen2 0.9.0`, `Relink`, and `stabby` for `id` and Roc Plugins

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
  - [glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
  - [musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md](./musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)
  - [abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)
  - [roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026.md](./roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026.md)

## 1. Executive Summary

**`libloading`** (`nagisa/rust_libloading`, ISC license, ~1.5K SLoC) is the Rust ecosystem's foundational dynamic-library loader wrapping POSIX `dlopen`/`dlsym`/`dlclose` and Windows `LoadLibraryExW`/`GetProcAddress`/`FreeLibrary` with lifetime-bound `Symbol<'lib, T>` handles that prevent loaded function pointers from outliving their parent `Library` ([nagisa/rust_libloading](https://github.com/nagisa/rust_libloading), [lib.rs/crates/libloading](https://lib.rs/crates/libloading)).

Across **`0.9.0` (Nov 5, 2025)** and **`0.9.1` (Nov 2026)**, `libloading` shipped its first breaking SemVer bump in years: raising MSRV to **Rust `1.88.0`**, adding optional **`no_std`** support (`std` feature flag), replacing `AsRef<OsStr>` with **`AsFilename`**, enabling zero-allocation **`c"symbol"` (`&CStr`)** symbol lookups, unifying Unix `dlerror` reporting under `Error::source()`, fixing **Windows interior-NUL filename truncation**, and dropping unnecessary **`-ldl` linking on `musl`** (`#195`) ([docs.rs `libloading::changelog::r0_9_0`](https://docs.rs/libloading/latest/libloading/changelog/r0_9_0/index.html), [nagisa/rust_libloading](https://github.com/nagisa/rust_libloading)).

For **`id`**, **`Fleet`**, and **Roc C-ABI dynamic plugins**, `libloading 0.9.1` remains the cleanest low-level loader when paired with an explicit C-ABI or `stabby` contract—provided hosts **never unload plugins that register TLS destructors, global allocators, or background threads** and **verify symbol types out-of-band** (e.g., via `abi-cafe` / `libabigail` or versioned manifest handshakes).

## 2. Architecture & `0.9.0`–`0.9.1` Breaking Migration Audit

### Core Lifetime-Safety Model & Platform Layer

- **`Symbol<'lib, T>` Borrowing**: `lib.get::<T>(c"entry")` ties the returned `Symbol` lifetime to `&'lib Library`, statically blocking use-after-`dlclose` across safe Rust references (unless the caller deliberately opts into `os::unix::Symbol::into_raw` or `os::windows::Symbol::into_raw`) ([lib.rs/crates/libloading](https://lib.rs/crates/libloading)).
- **Explicit `unsafe` Boundary**: Both `Library::new` (because OS loaders execute `.init_array` / `DllMain` arbitrary code on load) and `Library::get` (because the caller asserts the exact ABI signature `T` of the foreign symbol) remain `unsafe` ([`src/os/unix/mod.rs`](https://github.com/nagisa/rust_libloading/blob/master/src/os/unix/mod.rs)).
- **No Mangling**: Symbols are looked up verbatim (`extern "C"` unmangled names); Rust paths like `x::y` are invalid.

### Verified `0.9.0` & `0.9.1` Changes

| Release | Date | Key Verified Changes | Migration Impact |
| :--- | :--- | :--- | :--- |
| **`0.9.0`** | Nov 5, 2025 | **MSRV bumped to Rust `1.88.0`**; added `std` feature + **`no_std` support (`#184`)** (`OsStr`/`Path`/`PathBuf` gated behind `std`); replaced `AsRef<OsStr>` path arguments with **`AsFilename`**; incompatible **`Error` enum** changes + Unix `dlerror` now exposed via `Error::source()` (matching Windows); **Windows bug fix** rejecting filenames containing interior NUL bytes instead of silently truncating; **zero-alloc `c"symbol"` (`&CStr`)** support (`#174`, `#184`) while keeping `&[u8]` compatibility ([docs.rs `r0_9_0`](https://docs.rs/libloading/latest/libloading/changelog/r0_9_0/index.html)). | Check crates using `default-features = false` (must opt back into `std` for `Path`/`OsStr`), update exhaustive `libloading::Error` matches, and switch `b"sym\0"` lookups to `c"sym"` literals to eliminate per-lookup NUL validation/allocation. |
| **`0.9.1`** | Nov 2026 (`617bf5f`, `#202`) | **Dropped `-ldl` linking on `musl` (`#195`, Jul 4, 2026)**; added `RTLD_*` constants for `target_os = "qnx"` (QNX SDP 8.0, `#201`) ([nagisa/rust_libloading](https://github.com/nagisa/rust_libloading)). | Cleaner static/dynamic `musl` and Nix cross-compilation builds without spurious `-ldl` linker flags. |

## 3. Design Trade-Offs, Failure Modes & Unload/ABI Hazards

1. **Unloading (`dlclose` / `FreeLibrary`) Soundness Trap**: Even though `Symbol<'lib, T>` prevents calling a symbol after `Library` drops, **unloading a Rust or C++ dynamic library at runtime is still notoriously unsound** if the plugin spawned threads, registered `thread_local!` destructors (`__cxa_thread_atexit`), stored trait objects/closures inside host data structures, or pinned references to static strings (`&'static str`) inside host logs/errors. For long-lived `id` or `Fleet` hosts, prefer **leak-on-load (`std::mem::forget(lib)` / `Box::leak`)** or **process/Wasm isolation** instead of hot-unloading native `.so`/`.dll` plugins.
2. **No Built-In ABI or Type Verification**: `libloading` casts raw `dlsym`/`GetProcAddress` pointers to whatever `T` the caller writes. A mismatched struct layout, calling convention, or Rust compiler version between host and plugin causes immediate UB. Always pair `libloading` with a versioned C-ABI descriptor struct (magic + ABI version + struct size) or **`stabby`**.
3. **Platform Error-Handling & `dlerror()` Caveats**: POSIX specifies `dl*` functions as thread-safe with the notable historical exception of `dlerror()` on certain Unix platforms (e.g., FreeBSD), and Windows callers must guard DLL search paths (`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` / `LOAD_LIBRARY_SEARCH_SYSTEM32` via `os::windows::Library::load_with_flags`) to avoid current-working-directory DLL hijacking ([`src/os/unix/mod.rs`](https://github.com/nagisa/rust_libloading/blob/master/src/os/unix/mod.rs), [OpenByteDev/dlopen2](https://github.com/OpenByteDev/dlopen2)).
4. **Windows Interior-NUL Path Truncation (Fixed in `0.9.0`)**: Prior to `0.9.0`, passing a path containing an interior NUL byte on Windows silently truncated the path at the NUL; upgrading to `>= 0.9.0` closes this path-smuggling class.

## 4. Comparison: `libloading 0.9.1` vs. `dlopen2 0.9.0` vs. `Relink` vs. `stabby`

| Dimension | `libloading 0.9.1` | `dlopen2 0.9.0` (Oct 4, 2026) | `Relink` (`weizhiao/Relink`) | `stabby` (over `libloading`) |
| :--- | :--- | :--- | :--- | :--- |
| **Role** | Minimal OS `dlopen`/`LoadLibrary` wrapper | High-level struct-derive `dlopen` wrapper | Userspace Rust ELF runtime linker | ABI-stable Rust types + vtables |
| **API Style** | Manual per-symbol `lib.get::<T>(c"fn")` | `#[derive(WrapperApi)]` `Container<Api>` + `Option<fn>` ([dlopen2](https://github.com/OpenByteDev/dlopen2)) | Custom ELF loader, memory/file load, pluggable `mmap`/TLS ([Relink](https://github.com/weizhiao/Relink/blob/main/README.md)) | Stable `#[stabby]` traits/enums over `libloading` |
| **`no_std` Support** | Yes (`0.9.0+`, `#184`, without `Path`/`OsStr`) | `std`-oriented (`libc`, `windows-sys ^0.61`) ([docs.rs `dlopen2`](https://docs.rs/dlopen2/latest/src/dlopen2/lib.rs.html)) | Yes (`use-syscall`, custom TLS resolver) | Partial / plugin host layer |
| **Platform Coverage** | Linux, macOS, Windows, BSD, Android, QNX | Linux, macOS, Windows, Unix | ELF targets (Linux/Android/embedded) | Cross-platform via `libloading` |
| **License** | ISC | MIT | Open source (GitHub) | Apache-2.0 / MIT |
| **Primary Trade-Off** | Boilerplate for large symbol tables; raw C ABI | Smaller community (75 stars) than `libloading` (1.5k) | Bypasses `ld.so` (custom TLS/debugger/relocation risk) | Macro/type-system coupling across host & plugin |

## 5. Cross-Platform, Wasm & Android Implications

- **Android (`bionic` linker namespaces)**: On Android, `libloading` calls `bionic`'s `dlopen`, which enforces linker namespaces (restricting access to private system libraries) and requires 16 KB page alignment on Android 15+ / 17 for packaged `.so` plugins.
- **Nix & `musl` Static Binaries**: `libloading 0.9.1`'s removal of `-ldl` on `musl` (`#195`) eliminates link errors in pure `musl` builds, though remember that statically linked `musl` binaries (`crt-static`) still **cannot** `dlopen` dynamic glibc/musl `.so` plugins at runtime (see [musl 1.2.5–1.2.6 `dlopen` boundaries](./musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)).
- **WebAssembly (`wasm32`)**: `libloading` does not apply to `wasm32` hosts; dynamic plugin loading in browser/edge environments belongs on **Wasmi `2.0.0`** / **Wasmtime** or **Wasm Component Model**.

## 6. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**:
  - `libloading 0.9.0` (Nov 5, 2025): MSRV `1.88.0`, `std` feature & `no_std` (`#184`), `AsFilename`, breaking `Error` enum + `dlerror` via `Error::source()`, Windows interior-NUL error fix, zero-alloc `c"symbol"` (`#174`, `#184`) ([docs.rs `r0_9_0`](https://docs.rs/libloading/latest/libloading/changelog/r0_9_0/index.html)).
  - `libloading 0.9.1` (Nov 2026, `#202`): dropped `-ldl` on `musl` (`#195`) and added QNX `RTLD_*` constants (`#201`) ([nagisa/rust_libloading](https://github.com/nagisa/rust_libloading)).
  - `dlopen2 0.9.0` (Oct 4, 2026, MIT): `libc ^0.2`, `windows-sys ^0.61`, optional `dlopen2_derive ^0.5`, `Container<Api>` struct-loading API ([docs.rs `dlopen2 0.9.0`](https://docs.rs/dlopen2/latest/src/dlopen2/lib.rs.html), [OpenByteDev/dlopen2](https://github.com/OpenByteDev/dlopen2)).
- **Vendor / Community Claims**:
  - `Relink`'s README benchmarks report 6–33% lower load time on 9 of 10 system libraries (PCRE2 ~0.3% slower) and ~1/3 symbol-hit time vs. `libloading 0.9.0` (glibc) ([weizhiao/Relink](https://github.com/weizhiao/Relink/blob/main/README.md)); not independently reproduced here.
- **Speculation / Open Questions**:
  - Whether `Relink`'s userspace ELF loader is practical for sandboxed in-memory Roc/C plugin loading on Linux without tripping GDB/perf/unwinder tooling.

## 7. Concrete Relevance to `id`, `Roc`, `Fleet`, and Nix

- **Upgrade Floor (`libloading >= 0.9.1`)**: Standardize any Rust host in `developing-today/code` that loads native `.so`/`.dylib`/`.dll` modules (such as Roc host-platform shims or optional native plugins) on **`libloading 0.9.1`** to pick up zero-allocation `c"symbol"` lookups, the Windows interior-NUL fix, and clean `musl` linking (`#195`).
- **Safe Host Policy**:
  - Never unload native Rust/Roc `.so`/`.dll` plugins in-process unless proven free of TLS destructors and spawned threads; default to load-once (`leak`) or out-of-process/Wasm isolation.
  - On Windows, load plugins via explicit absolute paths and `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32` flags.
  - Use `dlopen2 0.9.0` only when a single host wraps a large (>15-function) C shared library where `#[derive(WrapperApi)]` eliminates manual `lib.get()` boilerplate.
- **Follow-Up Queue & Research Links**:
  - Evaluate **`gemmkit`** (x86-64, `aarch64` NEON, `wasm32 simd128`) against **`faer 0.24.4`** and **OpenBLAS `0.3.35`** for Lane 3 numerical kernel coverage.
  - Audit **`libloading`** usage across `developing-today/code` workspaces for `< 0.9.1` pins, `b"...\0"` allocations, and Windows DLL search-path flags.
