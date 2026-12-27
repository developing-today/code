# ELF Symbol Versioning, `DT_SONAME` & Safe `dlopen` Plugin ABI Boundaries

- **Status**: `r2` (Deep Research Article — Promoted from `r1` Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking**: `Refs #20785`
- **Related Catalog Entries**:
  - [Zig Cross-Compilation & `zig cc` Hermetic Toolchains](../software-tools/zig-cross-compilation-abi-hermetic-toolchains.md)
  - [Android 16 KB Memory Page Sizes & NDK ELF Alignment](./android-16kb-page-size-ndk-elf-alignment.md)
  - [WASI Preview 2 & Component Model](../protocols-standards/wasi-preview2-component-model.md)

## Executive Summary

Shipping dynamically linked native Linux binaries, FFI shared libraries, or `dlopen`-loaded plugins requires explicit engineering across four ELF mechanisms: **symbol visibility (`-fvisibility=hidden`)**, **`DT_SONAME` major-version discipline**, **GNU symbol versioning (`GLIBC_*` caps and custom version scripts)**, and **`dlopen` lookup-scope isolation (`RTLD_LOCAL`, `RTLD_NOW`, `RTLD_DEEPBIND`)** ([`dlopen(3)` man7](https://man7.org/linux/man-pages/man3/dlopen.3.html), [man7 Symbol Interposition Slides](https://man7.org/training/download/shlib_symbol_interposition_slides-mkerrisk-man7.org.pdf), [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild)). Unlike macOS's two-level Mach-O namespaces or WebAssembly's shared-nothing Component Model, Linux ELF's default flat global symbol lookup allows one shared object to silently interpose another's functions or globals—causing subtle heap corruption, ABI crashes, or `glibc` forward-incompatibility failures when deploying across heterogeneous Linux hosts.

## ELF Dynamic Linking Mechanics & Symbol Interposition

### 1. Link-Map Order & Global Lookup Scope (GLS)

When `ld-linux` loads an ELF executable, it builds a breadth-first **link-map** (global lookup scope) starting with the main executable, followed by its `DT_NEEDED` dependencies and any libraries opened with `RTLD_GLOBAL` ([man7 Symbol Interposition Slides](https://man7.org/training/download/shlib_symbol_interposition_slides-mkerrisk-man7.org.pdf), [Pernosco ELF Interposition](https://pernos.co/blog/interposition-rtld-local/)). Crucially, ELF objects declare _which_ undefined symbols they need (`.dynsym` `UND`) and _which_ libraries they depend on (`DT_NEEDED`), but **not** which symbol comes from which library. The dynamic linker resolves every undefined symbol against the **first** matching definition in the lookup scope.

- **Symbol Interposition Hazard (Conflicting `libz`, `libssl`, or `OpenBLAS`)**: If a host daemon links `libssl.so.3` globally (or Plugin A loads with `RTLD_GLOBAL`), and Plugin B statically bundles or links a different `libssl`/`libz`/`OpenBLAS` with unhidden global symbols, calls inside Plugin B can silently resolve to the host's (or Plugin A's) incompatible struct layouts—producing immediate `SIGSEGV` or silent memory corruption.
- **Debugging Interposition Live**: Run with `LD_DEBUG="libs symbols bindings versions"` to trace exact symbol lookup paths and final bindings across every loaded DSO ([man7 Symbol Interposition Slides](https://man7.org/training/download/shlib_symbol_interposition_slides-mkerrisk-man7.org.pdf)).

### 2. Isolation Flags: `RTLD_LOCAL`, `RTLD_NOW`, `RTLD_DEEPBIND`, & `-Bsymbolic`

- **`RTLD_LOCAL` (Default) + `RTLD_NOW`**: Keeps a plugin's exported symbols out of the global lookup scope so Plugin A cannot pollute Plugin B, while `RTLD_NOW` forces eager resolution at `dlopen()` time so missing symbols fail cleanly on load rather than crashing mid-execution ([`dlopen(3)`](https://linux.die.net/man/3/dlopen)). Note that `RTLD_LOCAL` still lets the host's global symbols interpose calls _made by_ the plugin unless the plugin hides internal symbols or uses `-Bsymbolic`/`RTLD_DEEPBIND`.
- **`RTLD_DEEPBIND` (glibc >= 2.3.4, non-POSIX)**: Places the plugin's own symbol scope _ahead_ of the global scope so a self-contained plugin resolves its own symbols first ([`dlopen(3)`](https://linux.die.net/man/3/dlopen)). **Hazard**: `RTLD_DEEPBIND` can break `LD_PRELOAD` allocators/profilers (`heaptrack`, `ASan`, TotalView HIA) and duplicate C++ RTTI/singleton state across host and plugin boundaries ([TotalView `RTLD_DEEPBIND` Docs](https://help.totalview.io/previous_releases/2024.4/HTML/TotalView/totalviewlhug-memory-debugging-requirements.34.15.html)).
- **Best Defense — Linker Version Scripts + `-fvisibility=hidden`**: Compile plugin internals with `-fvisibility=hidden` and pass a GNU linker version script (`--version-script=exports.map`) exposing _only_ the narrow `extern "C"` plugin entrypoints (`global: plugin_init; plugin_step; local: *;`). This prevents accidental interposition without needing `RTLD_DEEPBIND`.

### 3. `DT_SONAME`, `glibc` Version Caps & Automated ABI Gates

- **`glibc` Backward-Only Compatibility**: `glibc` guarantees backward compatibility (binaries built against `glibc N` run on `N+1`), never forward compatibility. By default, linking on a modern Linux distro binds symbols to the host's newest `GLIBC_2.xx` versions. Using **`cargo zigbuild --target x86_64-unknown-linux-gnu.2.28`** (or `aarch64-unknown-linux-gnu.2.17`) pins `glibc` symbol versions hermetically via Zig's bundled headers, verified in CI via `readelf -W --version-info --dyn-syms <bin> | grep 'Name: GLIBC'` ([rust-cross/cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild)).
- **Automated ABI Diffing (`libabigail` / `abidiff`)**: Red Hat's **`libabigail`** (`abidiff`, `abidw` XML ABI corpora) inspects DWARF debuginfo across two builds of an ELF `.so` to detect breaking struct layout changes, removed symbols, or changed function signatures automatically in CI ([Red Hat `libabigail` Guide](https://developers.redhat.com/articles/2024/05/20/application-binary-interface-compatibility-testing-libabigail)). For Rust crates exposing C FFI or Rust-to-Rust dynamic boundaries, pair `abidiff` on the compiled `cdylib` with `cargo-semver-checks` on the public Rust API.

## Native ELF `dlopen` vs. WASI Component Model (WIT)

| Dimension                          | Native ELF `.so` (`dlopen`)                                                                 | WASI `0.2` / `0.3` Component Model (WIT)                                                        |
| :--------------------------------- | :------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------- |
| **Memory & Fault Isolation**       | Shared address space; plugin UB crashes or compromises host                                 | Strict linear-memory sandbox + explicit capability virtualization + fuel metering               |
| **Symbol / Dependency Collisions** | High risk without version scripts, `-fvisibility=hidden`, and `RTLD_LOCAL`                  | Zero symbol collisions (shared-nothing WIT Canonical ABI)                                       |
| **Call Overhead**                  | Direct function pointer call (~1–5 ns, zero-copy pointers)                                  | Boundary lifting/lowering copies strings/lists across linear memories                           |
| **Cross-Platform / Portability**   | OS/arch/libc-specific (`glibc` version caps, `16 KB` Android ELF alignment)                 | Single `.wasm` artifact runs on Linux, macOS, Windows, Android, and browsers                    |
| **Best Role in Our Stack**         | Trusted high-throughput native libraries (`OpenBLAS`, GPU/audio drivers, Android NDK `.so`) | Untrusted/third-party plugins, deterministic `ROC Arcade` validators, cross-platform extensions |

## Failure Modes & Cross-Platform / Wasm / Android Implications

- **`dlmopen` + `RTLD_GLOBAL` Crash**: Per `dlopen(3)`, passing `RTLD_GLOBAL` to `dlmopen()` errors (since glibc 2.24), and calling `dlopen(..., RTLD_GLOBAL)` from inside a non-initial namespace triggers `SIGSEGV` ([`dlopen(3)` man7](https://man7.org/linux/man-pages/man3/dlopen.3.html)).
- **`cargo-zigbuild` Caveats**: Omitting `--target` silently bypasses Zig; invalid `glibc` suffixes fall back without relaying `zig cc`'s warning; Zig `0.15+` bundles `libc++ 19` headers requiring `clang 18+` for `bindgen` crates; macOS deployment targets use `MACOSX_DEPLOYMENT_TARGET` rather than target suffixes ([cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild)).
- **Android `16 KB` Page Alignment**: Android 15+ devices require ELF `PT_LOAD` segments in `.so` libraries to be `16 KB`-aligned (`-Wl,-z,max-page-size=16384`); mis-aligned native plugins fail `dlopen()` at runtime on modern ARM64 handsets (see [Android 16 KB Memory Page Sizes](./android-16kb-page-size-ndk-elf-alignment.md)).

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Launchpad` & `Fleet` Release Binaries**: Gate Linux release artifacts in CI with `readelf -W --version-info --dyn-syms` (enforcing a `GLIBC <= 2.28` ceiling via `cargo-zigbuild` or static `musl` builds) so `id`, `Launchpad`, and `Fleet` CLIs run cleanly across Debian/Ubuntu/RHEL/NixOS hosts.
- **`id` & `Super` Plugin Strategy**: Default all third-party and user-authored extensions to **WASI `0.2`/`0.3` WIT components** (see [WASI Component Model](../protocols-standards/wasi-preview2-component-model.md)) rather than native `dlopen` `.so` plugins, eliminating symbol interposition and memory-safety hazards entirely. Where native FFI `cdylib` bridges are unavoidable (e.g., Android NDK or local hardware drivers), enforce `-fvisibility=hidden`, strict version scripts, `RTLD_LOCAL | RTLD_NOW`, and `abidiff` CI checks.
- **`Roc` Host Platforms**: Keep Roc native host C-ABI shims minimal and symbol-hidden so compiled Roc apps never collide with host libc/allocator symbols.

## Epistemic Separation

### Verified Facts

- Linux ELF dynamic linking searches the breadth-first link-map / global lookup scope; `RTLD_LOCAL` is default, `RTLD_NOW` resolves eagerly, `RTLD_DEEPBIND` (glibc >= 2.3.4) searches local scope before global scope, and `RTLD_GLOBAL` inside a `dlmopen` non-initial namespace crashes with `SIGSEGV` ([`dlopen(3)` man7](https://man7.org/linux/man-pages/man3/dlopen.3.html), [`dlopen(3)` linux.die](https://linux.die.net/man/3/dlopen), [man7 Symbol Interposition Slides](https://man7.org/training/download/shlib_symbol_interposition_slides-mkerrisk-man7.org.pdf)).
- `cargo-zigbuild` targets specific `glibc` floors via `--target <triple>.<glibc_ver>` and verifies the resulting floor via `readelf -W --version-info --dyn-syms`; Zig `0.15+` requires `clang 18+` for `bindgen` ([rust-cross/cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild)).
- `libabigail` (`abidiff`) analyzes DWARF debuginfo and XML ABI corpora to detect ELF binary compatibility regressions ([Red Hat `libabigail` Guide](https://developers.redhat.com/articles/2024/05/20/application-binary-interface-compatibility-testing-libabigail)).

### Vendor / Tooling Claims

- `libabigail` maintainers emphasize that static DWARF-based ABI diffing catches layout and signature breaks systematically where runtime smoke tests miss unexercised code paths ([Red Hat `libabigail` Guide](https://developers.redhat.com/articles/2024/05/20/application-binary-interface-compatibility-testing-libabigail)).

### Speculation & Open Questions

- Whether `developing-today/code` should standardize all Linux release binaries on fully static `musl` (with `mimalloc` to avoid `musl`'s slow default allocator) vs. `cargo-zigbuild` `glibc 2.28` depends on NSS/DNS and `dlopen` GPU/audio needs per binary (`id` desktop needs `glibc`; headless `Fleet` agents fit `musl`).

## Primary Citations

- [Linux man-pages (`man7.org`) — `dlopen(3)` / `dlmopen(3)`](https://man7.org/linux/man-pages/man3/dlopen.3.html)
- [Michael Kerrisk (`man7.org`) — Symbol Interposition and Library Load Order](https://man7.org/training/download/shlib_symbol_interposition_slides-mkerrisk-man7.org.pdf)
- [Pernosco — ELF Symbol Interposition and `RTLD_LOCAL`](https://pernos.co/blog/interposition-rtld-local/)
- [Red Hat Developer — Application Binary Interface Compatibility Testing with `libabigail`](https://developers.redhat.com/articles/2024/05/20/application-binary-interface-compatibility-testing-libabigail)
- [rust-cross/cargo-zigbuild — GitHub Repository (`glibc` Version Targeting & `readelf` Audit)](https://github.com/rust-cross/cargo-zigbuild)
- [TotalView Documentation — `dlopen` and `RTLD_DEEPBIND` Interaction](https://help.totalview.io/previous_releases/2024.4/HTML/TotalView/totalviewlhug-memory-debugging-requirements.34.15.html)
