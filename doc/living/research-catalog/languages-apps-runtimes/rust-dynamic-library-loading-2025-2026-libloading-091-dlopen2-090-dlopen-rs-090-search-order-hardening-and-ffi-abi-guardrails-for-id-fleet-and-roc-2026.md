# Rust Dynamic Library Loading & ELF Linker Stack (2025–2026): `libloading` `0.9.1`, `dlopen2` `0.9.0`, and Pure-Rust `dlopen-rs` `0.9.0` — Search-Order Hardening, `bindgen` `0.9` Trait-Bound Migration, `no_std` In-Memory ELF Loading, and Rust `1.99.1`–`1.101` FFI/ABI Guardrails for `id`, `fleet`, and `roc`

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Living research note (producer-side static audit; `Refs #20785`)
- **Last verified**: 2026-12-30
- **Primary sources**:
  - [`libloading` on Lib.rs](https://lib.rs/crates/libloading) & [Fedora / Red Hat Bugzilla #2573282 (`rust-libloading-0.9.1`)](https://bugzilla.redhat.com/show_bug.cgi?id=2573282) (Nov 13–14, 2026)
  - [`rust-lang/rust-bindgen#3332`: Incompatibility with `libloading` 0.9.0](https://github.com/rust-lang/rust-bindgen/issues/3332) (Dec 2025–Feb 2026, fixed via `#3315`)
  - [`GrantSparks/grafton-ndi#290`: Hardening `libloading` 0.9 Windows `LoadLibraryExW`, macOS `@rpath`/`DYLD_LIBRARY_PATH`, and Unix `RTLD_NOW | RTLD_LOCAL` search order](https://github.com/GrantSparks/grafton-ndi/issues/290) (Nov 15, 2026)
  - [`dlopen2` `0.9.0` on Lib.rs](https://lib.rs/crates/dlopen2) & [Docs.rs (`dlopen2 0.9.0`, Oct 4, 2026)](https://docs.rs/dlopen2/latest/src/dlopen2/lib.rs.html)
  - [`dlopen-rs` `0.9.0` on Lib.rs](https://lib.rs/crates/dlopen-rs) (Nov 9, 2026 — pure-Rust `std`/`no_std` ELF dynamic linker)
  - [Rust Release Notes (`1.99.1`–`1.101`, Oct–Dec 2026)](https://doc.rust-lang.org/releases.html)

---

## Executive Summary

Dynamic library loading (`dlopen` / `LoadLibraryExW` / `dyld`) sits at the riskiest ABI boundary in native Rust, Zig, and Roc host stacks: type erasure at symbol lookup, OS-dependent search-path hijacking, `dlclose` destructor/TLS hazards, and cross-compiler calling-convention mismatches. Across late 2025 through December 2026, all three major Rust dynamic-loading tiers shipped `0.9.x` milestones alongside critical `rustc` FFI/ABI guardrails:

1. **`libloading` `0.9.0` -> `0.9.1` (Nov 2026, ISC, ~68.2M downloads/mo)**: Remains the de facto low-level OS wrapper (`Library::new`, `os::unix::Library::open`, `os::windows::Library::load_with_flags`) with borrow-checked `Symbol<'lib, T>` lifetimes. `0.9.0` introduced a breaking trait-bound change that initially broke `rust-bindgen` dynamic-loading codegen (`rust-bindgen#3332`, fixed in `#3315`).
2. **`dlopen2` `0.9.0` (July–Oct 2026, MIT, Rust 2024 edition, ~6.96M downloads/mo)**: Updated to `windows-sys ^0.61`, `libc ^0.2`, and `dlopen2_derive ^0.5`, offering zero-boilerplate struct-based symbol loading (`Container`/`WrapperApi`) that prevents dangling symbols without manual lifetime plumbing — while documenting `FreeBSD` `dlerror()` thread-safety and Windows `SetErrorMode` blocking caveats.
3. **`dlopen-rs` `0.9.0` (Nov 9, 2026, Apache-2.0, Rust `1.93.0+` / Rust 2024, 3.5K SLoC)**: A pure-Rust ELF dynamic linker built on `elf_loader` supporting `std` and `no_std` (`use-syscall` + `alloc`) on Linux `x86_64`, `AArch64`, and `RISC-V 64`, including in-memory `dlopen_from_binary`, ELF symbol version queries (`version` feature), an experimental `LD_PRELOAD` `cdylib` adapter, and an experimental standalone `rtld`.
4. **Rust `1.99.1`–`1.101` FFI/ABI Guardrails**: Fixed an `x86_64` `rustc` miscompilation of FFI `bool` return values (`1.99.1`, Oct 15, 2026), guaranteed mutual ABI compatibility between `extern "C"` and `extern "C-unwind"`, turned `no_mangle_generic_items` into a hard error, and added `invalid_runtime_symbol_definitions` (deny-by-default), `suspicious_runtime_symbol_definitions`, and `c_void_returns` lints.

**Bottom-line architectural recommendation for `developing-today/code` (`id`, `fleet`, `roc`):**

- **Use `libloading` `0.9.1` (pinned with explicit OS flags) for low-level host/plugin loaders** (such as Roc host/platform dynamic libraries, `stabby` plugins, or optional GPU/BLAS/NDI runtimes), enforcing **absolute paths + `RTLD_NOW | RTLD_LOCAL` on Unix** and **`LOAD_WITH_ALTERED_SEARCH_PATH` / `LOAD_LIBRARY_SEARCH_SYSTEM32` (never `flags = 0` on bare names) on Windows**.
- **Use `dlopen2` `0.9.0` (`WrapperApi` / `Container`) when binding a fixed C struct of 10+ exported symbols** to eliminate repetitive `lib.get::<...>(b"...")` boilerplate and dangling-symbol risks.
- **Treat `dlopen-rs` `0.9.0` as specialized/experimental (Linux ELF `no_std` / in-memory loading only)**: do not substitute its `cdylib` or standalone `rtld` for glibc `ld.so` in production `id`/`fleet` daemons (`dlinfo` is unimplemented and `dlerror` is a placeholder in `cdylib`).

---

## 1. Crate-by-Crate Comparison (Late 2026)

| Dimension                  | `libloading` `0.9.1`                                                                           | `dlopen2` `0.9.0`                                                                | `dlopen-rs` `0.9.0`                                                                                        |
| :------------------------- | :--------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Release / Ecosystem**    | `0.9.1` (Nov 2026; Fedora 46 `rust-libloading-0.9.1`); ~68.2M dl/mo                            | `0.9.0` (Jul/Oct 2026; Rust 2024); ~6.96M dl/mo                                  | `0.9.0` (Nov 9, 2026; Rust `1.93+`, Rust 2024); niche/embedded                                             |
| **License / Size**         | ISC (~1.5K SLoC)                                                                               | MIT (~1K SLoC + `dlopen2_derive ^0.5`)                                           | Apache-2.0 (~3.5K SLoC, built on `elf_loader`)                                                             |
| **Implementation**         | Thin wrapper over OS `dlopen` / `LoadLibraryExW`                                               | Thin wrapper + derive-based `Container`/`WrapperApi`                             | Pure-Rust ELF dynamic linker (`std` or `no_std` + `use-syscall`)                                           |
| **Platforms**              | Linux, macOS, Windows, BSDs, Android                                                           | Cross-platform Unix + Windows (`windows-sys ^0.61`, `libc ^0.2`)                 | Linux ELF only (`x86_64`, `AArch64`, `RISC-V 64`)                                                          |
| **In-Memory Loading**      | No (OS file path only)                                                                         | No (OS file path only)                                                           | **Yes** (`dlopen_from_binary` from ELF bytes in RAM)                                                       |
| **Symbol Versioning**      | Via `os::unix` / `dlvsym` manual FFI                                                           | Not built-in                                                                     | Optional `version` feature (`ElfLibrary::get_version`)                                                     |
| **Dangling Symbol Safety** | Borrow-checked `Symbol<'lib, T>` lifetime                                                      | `Container<T>` / `WrapperApi` owns library + symbols together                    | Borrow-checked symbol handle tied to `ElfLibrary`                                                          |
| **Known Caveats**          | `0.9.0` broke older `rust-bindgen` codegen (`#3332`); `flags = 0` on Windows allows CWD hijack | `FreeBSD` `dlerror()` thread-safety caveat; no `SetErrorMode` wrapper on Windows | `cdylib` lacks `dlinfo` and uses placeholder `dlerror`; standalone `rtld` not yet glibc `ld.so`-compatible |

---

## 2. Cross-Platform Search-Order & Hijacking Hardening (`libloading` 0.9)

A November 2026 security audit of real-world `libloading 0.9` loader code ([`GrantSparks/grafton-ndi#290`](https://github.com/GrantSparks/grafton-ndi/issues/290)) highlights a subtle, high-severity cross-platform trap that applies directly to any Rust/Zig/Roc host loading optional `.so`/`.dylib`/`.dll` plugins:

1. **Windows (`LoadLibraryExW` flags)**:
   - `libloading 0.9` forwards `load_with_flags` directly to `LoadLibraryExW` unchanged.
   - Passing `flags = 0` with a bare DLL filename triggers the legacy Windows standard search order — which **consults the current working directory (CWD) and relative `PATH` entries**, enabling trivial DLL planting attacks.
   - **Hardened policy**: Never pass `flags = 0` on bare names. Resolve every candidate to an **exact absolute path** (expanding only absolute `PATH` entries and rejecting relative/empty entries) and load with **`LOAD_WITH_ALTERED_SEARCH_PATH`** so the DLL's own transitive dependencies resolve beside it. For system DLLs, pass **`LOAD_LIBRARY_SEARCH_SYSTEM32`**.
2. **macOS (`dyld` / `@rpath` / `DYLD_LIBRARY_PATH`)**:
   - Avoid bare leaf-name candidates; use `@rpath/<name>` (backed by `LC_RPATH`) or explicit absolute paths.
   - Note that in unrestricted (non-hardened-runtime) macOS processes, `dyld` still consults `DYLD_LIBRARY_PATH` even when given an absolute path; security-sensitive loaders should verify the resolved image path matches the requested file (refusing silent substitution).
3. **Linux & Android (`dlopen` flags & Nix)**:
   - Open plugins with **`RTLD_NOW | RTLD_LOCAL`** (`os::unix::Library::open(Some(path), RTLD_NOW | RTLD_LOCAL)`). `RTLD_NOW` fails fast on unresolved symbols at load time rather than crashing later during lazy PLT resolution; `RTLD_LOCAL` prevents plugin symbols from polluting the global symbol table and colliding with host or sibling plugin symbols.
   - Under Nix, always pass absolute `/nix/store/...` paths (or verified `DT_RUNPATH` `$ORIGIN` relative paths) and never rely on `LD_LIBRARY_PATH` in production daemons.

---

## 3. Pure-Rust ELF Dynamic Linking (`dlopen-rs` `0.9.0`) & `no_std` Trade-Offs

[`dlopen-rs` `0.9.0`](https://lib.rs/crates/dlopen-rs) (Nov 9, 2026) represents an important architectural milestone for Linux ELF targets:

- **What it enables**:
  - Loading shared objects in **`no_std` + `alloc`** Linux environments via direct syscalls (`default-features = false, features = ["use-syscall"]`) — useful for static `musl` binaries (`crt-static`) where `musl`'s `dlopen` is a stub, or for minimal unikernel/sandboxed runtimes.
  - **`dlopen_from_binary`**: Mapping and relocating an ELF shared object directly from an in-memory byte slice without writing a temporary `.so` to disk (avoiding `memfd_create` + `/proc/self/fd/N` workarounds on restricted filesystems).
  - **Explicit ELF symbol version queries** (`version` feature -> `ElfLibrary::get_version`).
- **Why it is NOT a drop-in replacement for glibc `ld.so` yet**:
  - The `cdylib` C ABI adapter (`libdlopen.so` for `LD_PRELOAD`) explicitly notes that `dlinfo` is unimplemented and `dlerror` is a placeholder.
  - The standalone `rtld` (`cargo +nightly build-rtld`, `x86_64` Linux) is explicitly experimental and not yet fully compatible with glibc `ld.so` (complex TLS models, `dlmopen` namespaces, `DT_AUDIT`, and `r_debug` GDB integration remain edge-case heavy).

---

## 4. `rust-bindgen` `0.9` Migration & Rust `1.99.1`–`1.101` FFI/ABI Guardrails

Teams upgrading `libloading` from `0.8` to `0.9.1` alongside late-2026 Rust toolchains should account for five verified changes:

1. **`rust-bindgen` + `libloading 0.9` compatibility**: `libloading 0.9.0` tightened trait bounds in its constructor API, breaking `bindgen --dynamic-loading` generated wrappers until `rust-bindgen` merged `#3315` (tracked in [`rust-bindgen#3332`](https://github.com/rust-lang/rust-bindgen/issues/3332)). Pin `bindgen` >= the `#3315` release before bumping `libloading` to `0.9.1`.
2. **`rustc` `1.99.1` `x86_64` FFI `bool` return fix** ([Rust Release Notes](https://doc.rust-lang.org/releases.html), Oct 15, 2026): Fixed a `rustc` miscompilation of `bool` return values across FFI on `x86_64` — a mandatory minimum-toolchain floor for any crate calling `extern "C" fn(...) -> bool` via `libloading`/`dlopen2`.
3. **`extern "C"` <-> `extern "C-unwind"` mutual ABI compatibility**: Now guaranteed by Rust, allowing host loaders to declare `extern "C-unwind"` on boundary shims where controlled unwinding is intended while remaining ABI-compatible with `extern "C"` symbols (though panicking across an `extern "C"` plugin boundary without an explicit catch/unwind contract remains UB).
4. **Hard error on `no_mangle_generic_items` & new symbol lints**: Generic `#[no_mangle]` exports are now a hard compile error, `invalid_runtime_symbol_definitions` (`memcmp`, `memset`, `strlen`, ...) is deny-by-default, and `c_void_returns` warns when returning `core::ffi::c_void` directly (a classic C-to-Rust FFI translation bug).
5. **Unloading (`dlclose`) hazard remains universal**: Neither `libloading`, `dlopen2`, nor `dlopen-rs` can make unloading a Rust/C++ `.so` safe if the library registered thread-local destructors (`#[thread_local]` / `thread_local!`), spawned background threads, or leaked `'static` pointers/trait objects into the host. For long-lived `id`/`fleet` daemons, prefer **process-lifetime plugin handles** (leak or hold in `OnceLock` until exit) or isolate untrusted/reloadable plugins in **Wasm Components (`wasmtime`)** rather than calling `dlclose`.

---

## 5. Concrete Recommendations for `developing-today/code`

1. **`pkgs/id` & `fleet` Dynamic Plugin / Optional Runtime Loader Policy**:
   - Standardize on `libloading` `0.9.1` for low-level dynamic loading (or `dlopen2` `0.9.0` for multi-symbol C API tables), wrapped in a tiny internal loader module that **forbids relative paths and Windows `flags = 0`**, defaults Unix to `RTLD_NOW | RTLD_LOCAL`, and holds loaded libraries for process lifetime unless explicit `dlclose` safety is proven.
2. **Roc Host / Platform Dynamic ABI**:
   - Enforce Rust `>= 1.99.1` (already satisfied by `1.101`) so the `x86_64` FFI `bool` return miscompilation fix and `c_void_returns` / `invalid_runtime_symbol_definitions` lints guard Roc-to-Rust C ABI boundaries.
3. **Static `musl` Builds (`crt-static`)**:
   - Keep `dlopen-rs` `0.9.0` on the watchlist specifically for `no_std` / static-musl Linux binaries that need optional ELF plugin loading without linking glibc, but gate any adoption behind integration tests covering TLS, `r_debug` symbolication, and error reporting.

---

## Related Research Catalog Entries

- [`stabby` 72.116 & Rust ABI-Stable Plugin Boundaries (2025–2026): Niche Sum Types, Vtables, `libloading`, and Safe Linking](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [ELF `IFUNC` Relocation-Time Execution, `DT_RELR`, and Safe CPU Dispatch for `id`, `fleet`, and `roc` DLL Boundaries](./elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)
- [glibc 2.43–2.44 Dynamic Linker Breakthroughs: `mfixup` Chained Fixups, Direct Binding, and `ld.so`/`libc` Decoupling](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [musl 1.2.5–1.2.6 CVEs, Rust 1.93 Bundled Sysroot, `crt-static`, and `dlopen` Boundaries vs. glibc 2.44](./musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)
- [`rust-bindgen` 0.71–0.73.2 & `cbindgen` 0.28–0.29.3: Rust 2024, C23 ABI, and DLL FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
- [Rust 1.101 (Dec 2026) Release Audit: Stabilizations, ABI, Cargo, and Migration for `id`, `fleet`, and `roc`](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [`abi-cafe` & `libabigail` (`abidiff`): Cross-Compiler C ABI Verification for Rust, Zig, and Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
