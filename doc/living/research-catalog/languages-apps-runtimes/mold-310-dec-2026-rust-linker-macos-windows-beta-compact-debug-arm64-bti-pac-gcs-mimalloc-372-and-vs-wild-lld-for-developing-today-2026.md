# `mold 3.1.0` (Dec 24, 2026): Rust Linker Adds macOS & Windows Beta, `--compact-debug`, ARM64 BTI/PAC/GCS, `mimalloc 3.7.2`, and Embedded `mold-wrapper.so` vs. `wild` and `lld` for `developing-today/code`

- **Status**: Living Research Reference (Verified December 2026)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Primary Issue Reference**: Refs #20785
- **Scope**: Analysis of **`mold 3.1.0`** (released December 24, 2026, two months after the `mold 3.0.0` C++-to-Rust rewrite), covering its first beta Mach-O (macOS `ARM64`/`x86-64`) and PE/COFF (Windows `x86-64`) linkers, `--compact-debug`, ARM64 BTI/PAC/GCS control-flow protections, `mimalloc 3.7.2` peak-RAM reductions, musl Linux tarballs + `crates.io` (`cargo install mold`), and direct trade-offs against **`wild-linker/wild`** (Oct 2026), `rust-lld` / `lld-link`, and Apple `ld` for Rust, Zig, Android, and Nix builds in `developing-today/code`.
- **Related Catalog Notes**:
  - [`mold 3.0.0` Rust Rewrite, SFrame v3, Android APS2, and `wild` Oct 2026 Comparison](./mold-300-rust-rewrite-sframe-v3-android-aps2-asplos27-and-wild-oct-2026-comparison-2026.md)
  - [`wild` Linker and `libwild` (2025–2026): Default Wasm, Linker-Plugin LTO, and Kernel Scripts](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [Windows PE/COFF Fast Linking: `lld-link` vs. MSVC `link.exe` and ARM64EC](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
  - [`mimalloc v3.7.2` (Nov 2026): `theap` Exit Fixes, `MI_` Env Prefix, and Swift/C23 ABI](./mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh.md)
  - [LLVM BOLT Stripped ELF PLO, BRAY Tracing, Parallel DWARF, and ARM64 BTI](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
  - [Rust 1.90 to 1.92 (2025–2026): Default `rust-lld` Linker on `x86_64-linux`](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)

## 1. Executive Summary

Less than three months after shipping the full C++-to-Rust rewrite in **`mold 3.0.0`** (October 5, 2026), Rui Ueyama released **`mold 3.1.0`** (`8293c8b`, MIT license) on **December 24, 2026** ([`rui314/mold` Releases](https://github.com/rui314/mold/releases); [XERJ Dec 25, 2026](https://xerj.org/rust/mold-3-1-0-rust-linker-macos-windows); [DEV Community Dec 25, 2026](https://dev.to/joho_todai/rui-ueyamas-mold-31-adds-windows-and-macos-support-linking-chromium-4-5x-faster-than-his-own-4gm6)). For multi-platform Rust/C/C++ monorepos like `developing-today/code`, `3.1.0` changes the linker matrix in five concrete ways:

1. **Cross-OS Expansion (Beta Mach-O & PE/COFF)**: `mold 3.1.0` adds first-release beta linkers for **macOS (`ARM64`, `x86-64`)** and **Windows (`x86-64`)** without touching the production ELF linker. Both already link Chromium and Clang; author-reported benchmarks claim **1.7x faster** than Apple's `ld` on macOS (Chromium), **4–5x faster** than LLVM's `lld-link` on Windows (Chromium), and **4.5x faster** than Microsoft's `link.exe` on Windows (Godot).
2. **Hermetic Packaging & Nix Wins**: `mold` is now on **`crates.io`** (`cargo install mold`, requiring Rust `1.99+` and a C compiler per README), ships prebuilt **musl Linux tarballs** (`x86_64-linux-musl`, `aarch64-linux-musl`), and **embeds `mold-wrapper.so` directly inside the `mold` binary** so Nix/CI wrappers no longer juggle a separate shared object.
3. **ARM64 Hardening & Size Reduction**: Adds **ARM64 BTI, PAC, and GCS** control-flow protections (`-z force-bti`, `-z pac-plt`) and symbol-table compression (author-reported **21 MiB smaller** ARM64 Chromium binary).
4. **Lower Peak Link RAM via `mimalloc 3.7.2`**: Updating the bundled allocator to `mimalloc 3.7.2` cut peak RSS by **8–14%** when linking release builds of Chrome, Clang, and Firefox.
5. **Debug-Info Compaction (`--compact-debug`)**: Discards DWARF records for dead/omitted functions and re-encodes remaining debug info, cutting uncompressed debug info by **33%** (Godot), **31%** (Clang), and **18%** (Firefox) at the cost of extra link time.

## 2. Late-2026 Rust Linker Matrix (`mold 3.1.0` vs. `wild` vs. `rust-lld` / `lld-link`)

| Linker                                | Language & License                 | ELF (Linux / Android)                                                                                       | macOS (Mach-O)                                                               | Windows (PE/COFF)                                                           | Wasm / Embeddable Library                                     | Best Role in `developing-today/code`                                                                                  |
| :------------------------------------ | :--------------------------------- | :---------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- | :-------------------------------------------------------------------------- | :------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------- |
| **`mold 3.1.0`** (Dec 24, 2026)       | Rust (MIT)                         | **Production** (Gentoo-tested in `3.0.0`; Android APS2 `--pack-dyn-relocs=android+relr`; ARM64 BTI/PAC/GCS) | **Beta** (`ARM64` & `x86-64`; `ld64.mold`; `1.7x` vs Apple `ld` on Chromium) | **Beta** (`x86-64`; `mold-link.exe` / `mold-lib.exe`; `4–5x` vs `lld-link`) | No Wasm target; standalone CLI binary                         | **Default fast dev/CI linker on Linux (`x86_64` & `aarch64`)**; opt-in beta trial on macOS/Windows dev machines.      |
| **`wild-linker/wild`** (Oct 23, 2026) | Rust (Apache-2.0 / MIT)            | **Active** (links Linux kernel modules; GOT-based RELR `#2196`; avoids `btrfs`/`vfat` `mmap`)               | Early progress (self-links on Mac; not default yet)                          | Not production                                                              | **Wasm enabled by default** + **in-memory `libwild`** library | **Watch / prototype for embedded compiler linking (`roc` / JITs)** and Wasm-native toolchains where `libwild` shines. |
| **`rust-lld` / `lld-link`**           | C++ (Apache-2.0 w/ LLVM exception) | **Production default** in `rustc 1.90+` on `x86_64-linux`                                                   | Production (`ld64.lld`)                                                      | Production (`lld-link`, ARM64EC)                                            | Production (`wasm-ld`)                                        | **Production release-CI baseline** across Linux/Android/Wasm/Windows until `mold 3.1` Mach-O/COFF exits beta.         |

_Sources: [`rui314/mold` Releases](https://github.com/rui314/mold/releases), [`rui314/mold` README](https://github.com/rui314/mold), [`wild-linker/wild` Releases (Oct 23, 2026)](https://github.com/wild-linker/wild/releases/), [XERJ (Dec 25, 2026)](https://xerj.org/rust/mold-3-1-0-rust-linker-macos-windows), [DEV Community (Dec 25, 2026)](https://dev.to/joho_todai/rui-ueyamas-mold-31-adds-windows-and-macos-support-linking-chromium-4-5x-faster-than-his-own-4gm6)._

## 3. Benchmarks & Provenance Audit

> **Benchmark Provenance Note (Author-Reported Benchmarks)**: All speedup and size figures in `mold 3.1.0` (`1.7x` vs. Apple `ld` on macOS Chromium, `4–5x` vs. `lld-link` on Windows Chromium, `4.5x` vs. `link.exe` on Windows Godot, `8–14%` peak RSS reduction via `mimalloc 3.7.2`, and `18–33%` debug-info reduction via `--compact-debug`) are **author-reported** by Rui Ueyama in the `mold 3.1.0` release notes. `mold`'s ELF comparison suite against `lld` and `wild` (Threadripper 7980X 64-core Ubuntu 24.04 & Apple M1 Ultra Fedora Asahi 42) publishes its full linker inputs on Zenodo for independent reproduction ([`rui314/mold` README](https://github.com/rui314/mold)). Re-measure on our actual `developing-today/code` Rust workspaces before switching release CI linkers.

### 3.1 Safety & Reliability Gains From the Rust Rewrite (`3.0.0` -> `3.1.0`)

- **Bounds-Checked Input Parsing**: Where C++ `mold 2.42.1` could read out of bounds and segfault on corrupted object files, Rust `mold 3.0+` halts cleanly with a bounds-check panic.
- **Full Distribution Regression Gate**: Before `3.0.0`, Ueyama built every package in Gentoo Linux with zero regressions; `3.1.0` also fixed a rare crash on massive binaries like Chrome.
- **Filesystem & Thread-Contention Caveats (`wild` vs. `mold`)**: `wild`'s Oct 2026 release notes highlight a useful Linux kernel pitfall for _all_ high-concurrency linkers — writing output files via `mmap` on `btrfs` or `vfat` (or overwriting existing outputs under high thread counts) triggers Linux per-inode mutex contention. Keep Cargo `target/` directories on `ext4`/`xfs`/`tmpfs` regardless of whether you use `mold` or `wild`.

## 4. Integration Mechanics & Failure Modes

- **Linux Cargo Configuration (`.cargo/config.toml`)**:
  ```toml
  [target.'cfg(target_os = "linux")']
  linker = "clang"
  rustflags = ["-C", "link-arg=-fuse-ld=mold"]
  ```
  _(With GCC `12.1+`, `linker = "clang"` can be omitted if `ld.mold` is on `PATH`; `cargo install mold` requires creating the symlink `ln -s mold ~/.cargo/bin/ld.mold` on Linux or `ld64.mold` on macOS.)_
- **Windows Beta Integration**: Replace `link.exe` with `mold-link.exe` and `lib.exe` with `mold-lib.exe`; LLVM LTO requires `LTO.dll` from an LLVM `bin/` directory on `PATH`. Note that `mold 3.1.0` Windows support is **`x86-64` only** (no Windows `ARM64EC` yet — keep `lld-link` for `ARM64EC`).
- **Android & ARM64 Notes**: `mold` supports Android packed dynamic relocations (`--pack-dyn-relocs=android+relr`, APS2) and now ARM64 BTI/PAC/GCS (`-z force-bti`, `-z pac-plt`), which pairs directly with our Android 16 KB page-size alignment and LLVM BOLT ARM64 BTI release audits. Keep Android NDK `lld` as the signed release-APK linker until `mold` passes our NDK r29–r31 16 KB `PT_LOAD`/`RELRO` CI gate.
- **`--compact-debug` Trade-Off**: Great for shrinking archived CI debug symbols and `id`/`fleet` release artifacts with split/attached DWARF, but **do not enable `--compact-debug` in local edit-compile-test loops** because re-encoding DWARF adds link-time overhead.

## 5. Concrete Relevance to `developing-today/code`

1. **Linux Dev & Nix Binary Cache (`id`, `fleet`, `super`)**: Upgrade dev shells and Nix packages from `mold 2.42`/`3.0` to **`mold 3.1.0`** to pick up the embedded `mold-wrapper.so`, musl static tarballs, `mimalloc 3.7.2` 8–14% peak RSS savings on memory-constrained CI runners, and ARM64 BTI/PAC/GCS flags.
2. **macOS / Windows Developer Loops**: Offer `mold 3.1.0` (`ld64.mold` / `mold-link.exe`) as an **opt-in local developer profile** while keeping Apple `ld` and `lld-link` as the deterministic release-CI linkers until Mach-O and PE/COFF graduate from beta.
3. **Roc Compiler & Embedded Linking**: Continue tracking **`wild-linker/wild`'s in-memory `libwild`** (Oct 2026) and default Wasm support for potential in-process linking inside Roc/Zig host toolchains, where `mold`'s CLI-only architecture does not compete.

## 6. Open Questions & Follow-Up Verification

1. **Benchmark `mold 3.1.0` vs. `rust-lld` & `wild` on `developing-today/code` Workspaces**: Measure incremental debug link time, peak RSS, and `--compact-debug` artifact size on `id` and `fleet` (`x86_64-linux` and `aarch64-darwin`).
2. **Verify `mold 3.1.0` + Android 16 KB Alignment (`PT_LOAD` / `RELRO`)**: Confirm `--pack-dyn-relocs=android+relr` + `-z max-page-size=16384` passes `readelf` 16 KB alignment checks on `aarch64-linux-android`.
3. **Check `cargo install mold` MSRV Drift**: `mold` README specifies Rust `1.99+` (while third-party summaries cite `1.95+`); pin via Nix/prebuilt release tarball rather than `cargo install` in CI for deterministic builds.

## 7. References

1. [GitHub — `rui314/mold` Releases (`v3.1.0`, Dec 24, 2026 & `v3.0.0`, Oct 5, 2026)](https://github.com/rui314/mold/releases) — Official release notes for beta macOS/Windows linkers, Rust rewrite, `--pack-dyn-relocs=android+relr`, and musl tarballs.
2. [GitHub — `rui314/mold` README](https://github.com/rui314/mold) — `cargo install mold` (Rust `1.99+`), `ld.mold`/`ld64.mold` symlinks, Cargo config, and Zenodo Threadripper 7980X / M1 Ultra benchmark suite.
3. [XERJ — `mold 3.1.0`: Rust Linker for Mac and Windows (Dec 25, 2026)](https://xerj.org/rust/mold-3-1-0-rust-linker-macos-windows) — Detailed breakdown of `3.1.0` benchmarks, `mimalloc 3.7.2` 8–14% RSS drop, `--compact-debug` DWARF savings, ARM64 BTI/PAC/GCS, and embedded `mold-wrapper.so`.
4. [DEV Community — Rui Ueyama's `mold 3.1` Adds Windows and macOS Support (Dec 25, 2026)](https://dev.to/joho_todai/rui-ueyamas-mold-31-adds-windows-and-macos-support-linking-chromium-4-5x-faster-than-his-own-4gm6) — Context on `lld-link` comparison, `mold-link.exe`/`mold-lib.exe` + `LTO.dll`, 21 MiB ARM64 Chromium symbol-table shrink, and Gentoo regression testing.
5. [GitHub — `wild-linker/wild` Releases (Oct 23, 2026)](https://github.com/wild-linker/wild/releases/) — Default Wasm support, Linux kernel module linker scripts, Mac self-linking progress, in-memory `libwild`, `btrfs`/`vfat` `mmap` avoidance, and GOT-based RELR (`#2196`).
