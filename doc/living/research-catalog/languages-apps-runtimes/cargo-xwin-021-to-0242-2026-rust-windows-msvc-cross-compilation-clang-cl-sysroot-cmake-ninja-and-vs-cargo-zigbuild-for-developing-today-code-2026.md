# `cargo-xwin` `v0.21`–`v0.24.2` (2026) — Cross-Compiling Rust & C/C++ Windows MSVC Targets from Linux/macOS/Nix Without Windows, Pre-Fetched Sysroots, and vs. `cargo-zigbuild`

- **Category:** Languages, Apps & Runtimes (`research-library-lane3`)
- **Primary Sources:** [`rust-cross/cargo-xwin` Repository & README](https://github.com/rust-cross/cargo-xwin), [`rust-cross/cargo-xwin` Releases (`v0.21.0`–`v0.24.2`, Jan–Nov 26, 2026)](https://github.com/rust-cross/cargo-xwin/releases), [Rust 32-Bit Windows After `1.100`: Keeping `i686` Builds via `cargo-xwin` (Dec 23, 2026)](https://nihardaily.com/posts/rust-is-dropping-32-bit-windows-hosts-your-i686-builds-can-stay), [Build for Windows on a Mac with `cargo-xwin` (ModernCI, Dec 2026)](https://modernci.dev/docs/build-for-windows/)
- **Last Verified:** 2026-12-28
- **Tracking:** `Refs #20785`

## Executive Summary

**`cargo-xwin`** (`rust-cross/cargo-xwin`, maintained by `@messense`) cross-compiles Rust Cargo projects (and their C/C++ `cc`/`cmake` native dependencies) directly to **Windows MSVC targets** (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`, `i686-pc-windows-msvc`) from Linux, macOS, or WSL without running a Windows build host. Across 2026 (`v0.21.0` in Jan 2026 → `v0.23.0` in Apr 2026 → **`v0.24.2`** on Nov 26, 2026, GPG-signed with prebuilt `aarch64`/`armv7` musl Linux binaries), `cargo-xwin` matured its dual backend (`xwin` with `clang-cl`, plus **`windows-msvc-sysroot`** with `clang` via `--msvc-sysroot` / `XWIN_MSVC_SYSROOT` for offline/hermetic builds), automatic CMake+Ninja toolchain generation, and shell-escaped compiler flag propagation (`CC_SHELL_ESCAPED_FLAGS=1`).

With Rust `1.100` dropping 32-bit Windows (`i686`) hosts and Windows CI runners costing significantly more than Linux/Nix builders, `cargo-xwin` is the primary way for `developing-today/code` to produce native MSVC-ABI Windows binaries and DLLs from Linux/Apple Silicon/Nix CI—while keeping a strict eye on its **Microsoft Visual Studio SDK license acceptance requirement** and **Windows runtime test boundary** (Wine/WSL vs. native Windows test runners).

## Architecture & Compilation Pipeline

### Toolchain, Sysroot & Backend Model

`cargo-xwin` orchestrates three pieces to replace Visual Studio's `cl.exe` and `link.exe` on non-Windows hosts:

1. **Compiler Frontend (`clang-cl` or `clang`):** Defaults to `clang-cl` (MSVC flag-compatible) paired with LLVM's `lld-link` and `llvm-lib` (requiring `clang` and, for assembly crates, `rustup component add llvm-tools` or full LLVM). Setting the backend to `clang` enables the pre-existing `windows-msvc-sysroot` path.
2. **CRT & Windows SDK Provisioning (`xwin` vs. `XWIN_MSVC_SYSROOT`):**
   - **Managed `xwin` cache:** Downloads Microsoft Visual Studio CRT and Windows SDK packages (controlled via `XWIN_VERSION` [default `17`], `XWIN_ARCH` [default `x86_64,aarch64`; supports `x86,x86_64,aarch,aarch64`], `XWIN_VARIANT` [default `desktop`; supports `onecore`, `spectre`], `XWIN_SDK_VERSION`, `XWIN_CRT_VERSION`, `XWIN_INCLUDE_DEBUG_LIBS`, and `XWIN_MANIFEST`).
   - **Hermetic / Offline Sysroot (`--msvc-sysroot` / `XWIN_MSVC_SYSROOT`, `clang` backend only):** Points directly at an existing `windows-msvc-sysroot` directory without modifying it, without requiring a `DONE` marker, and **failing fast** on an invalid path instead of silently falling back to a network download—ideal for sandboxed Nix derivations and air-gapped CI.
3. **Native C/C++ Build Integration:** Propagates native compiler flags with shell quoting (`CC_SHELL_ESCAPED_FLAGS=1`) and automatically generates a CMake toolchain file for crates using the `cmake` crate (requiring `ninja` on `PATH`).

### Execution & Testing Modes

- **Wine (`cargo xwin test`):** Runs unit/integration tests under Wine on Linux (also packaged in the official `messense/cargo-xwin` Docker image).
- **WSL Native Windows Interop:** On WSL, setting `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER="/usr/bin/env"` runs compiled `.exe` tests natively on the Windows host without Wine.
- **Native Windows Test Gate:** For GUI, Direct3D/Vulkan, `ARM64` hardware, or DLL loader-lock edge cases, cross-compilation builds the artifacts cheaply on Linux/macOS (ModernCI benchmarked a full macOS Apple Silicon → `x86_64-pc-windows-msvc` Rust app build at ~118 s in Dec 2026) and ships them to a short-lived Windows test runner.

## Trade-Offs, Failure Modes & Gotchas

1. **Microsoft SDK License Boundary:** Using `cargo-xwin` requires accepting the Microsoft Visual Studio / Windows SDK license (`https://go.microsoft.com/fwlink/?LinkId=2086102`). Nix/R2 binary caches containing redistributed Microsoft CRT/SDK files must remain **private** (never published to a public unauthenticated cache).
2. **`cargo xwin env` Limitation:** `cargo xwin env` cannot export flags requiring Cargo `--config` arguments (including library paths containing spaces); invoke `cargo xwin build`/`check`/`test` directly in those cases.
3. **`XWIN_MANIFEST` Cache Staleness:** `XWIN_MANIFEST` replaces only the channel manifest (the package manifest and listed packages are still fetched) and is **ignored if the cache directory is already populated**—always clear the cache when changing `XWIN_MANIFEST`.
4. **32-Bit (`i686`) & `aarch64` Coverage:** Because `XWIN_ARCH` defaults to `x86_64,aarch64`, projects targeting `i686-pc-windows-msvc` (increasingly cross-compiled after Rust `1.100` dropped 32-bit Windows hosts) must explicitly add `x86` to `XWIN_ARCH`. Conversely, while `aarch64-pc-windows-msvc` compilation is supported, runtime testing still requires Windows on Arm hardware (not Wine on `x86_64`).

## Comparison: `cargo-xwin` vs. `cargo-zigbuild` vs. Native Windows CI

| Dimension                       | `cargo-xwin` (`v0.24.2`)                                              | `cargo-zigbuild` (`0.20`–`0.25`)                                  | Native Windows GitHub Runner        |
| ------------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------- | ----------------------------------- |
| Target ABI                      | **Windows MSVC** (`*-pc-windows-msvc`)                                | Windows GNU/MinGW (`*-pc-windows-gnu`), Linux glibc-pinned, macOS | Windows MSVC (`*-pc-windows-msvc`)  |
| MSVC C++ / WinSDK / DLL Interop | **Full** (links real Microsoft CRT/WinSDK `.lib`s via `lld-link`)     | Limited (MinGW headers/libs; C++ ABI mismatch with MSVC DLLs)     | Full (native `cl.exe` / `link.exe`) |
| Offline / Hermetic Nix Fit      | Strong with `XWIN_MSVC_SYSROOT` (`clang` backend) + private cache     | Excellent (pure MIT Zig toolchain; public cache safe)             | Poor (hosted Windows VM)            |
| SDK Redistribution License      | Restricted (Microsoft SDK license; keep sysroot cache private)        | Permissive (MIT/BSD)                                              | Covered by hosted runner            |
| Runtime Test Fidelity           | Wine or WSL (`env` runner); native Windows still needed for GPU/ARM64 | Wine only                                                         | 100% native Windows                 |

## Concrete Relevance to `developing-today/code`

1. **Linux/macOS → Windows MSVC Cross-Builds for `id`, `Launchpad` & ROC Arcade Hosts:** Use `cargo-xwin` (`v0.24.2+`) with pinned `XWIN_MSVC_SYSROOT` (`clang` backend, fail-fast on missing path) and `ninja` on Linux/Nix builders to compile Windows `x86_64`/`aarch64` MSVC binaries and DLLs without paying for full Windows build minutes.
2. **Private-Only Sysroot Caching in Cloudflare R2:** Never push splatted Microsoft CRT/SDK derivations into a public R2 Nix binary cache; restrict `windows-msvc-sysroot` blobs to private/authenticated CI caches and store only our compiled artifacts publicly.
3. **Split Build vs. Smoke-Test in CI:** Build Windows MSVC artifacts via `cargo-xwin` on Linux, run fast unit tests under Wine where feasible, and reserve Windows runners strictly for thin integration/GPU/DLL-load smoke tests.

## Related Catalog Entries

- [`cargo-zigbuild` `0.20`–`0.25`: Rust Cross-Compilation, glibc Pinning, Zig `0.15`/`0.16` & macOS `universal2` (2026)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [Windows PE/COFF Fast Linking: `lld-link` vs. `msvc link` & ARM64EC (2026)](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
- [ARM64EC & ARM64X Rust DLL ABI, FLS & LLVM `22.1` (2026)](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)
- [Rust `1.100` & `1.100.1`: Never Type, Allocator API, `DropGuard`, Cargo Min Publish Age & `build-dir` Migration (2026)](./rust-1100-and-11001-never-type-allocator-api-dropguard-cargo-min-publish-age-and-build-dir-migration-2026.md)
- [Crane `0.21`–`0.24.0`: Nix Incremental Rust Builds, Cross-Toolchain & Cloudflare R2 Cache (2026)](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [PyO3 `0.28`–`0.30.1`: Windows `raw-dylib` Linking, Free-Threaded Python `3.15` & `abi3` Soundness (2026)](./pyo3-028-to-0301-2026-windows-raw-dylib-linking-free-threaded-python-315-abi3-soundness-and-rustsec-fixes-2026.md)
