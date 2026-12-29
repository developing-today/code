# mold 3.0.0 Rust Rewrite, SFrame v3, Android APS2 Relocations, ASPLOS '27 Paper & Wild Oct 2026 Comparison

- **Research Lane:** Lane 3 — Languages, Apps & Runtimes
- **Batch:** `lane3-b067` (`research-library-lane3-b067-v1`)
- **Verified Date:** 2026-12-24
- **Tracking Issue:** Refs #20785
- **Primary Sources:**
  - [rui314/mold GitHub Repository](https://github.com/rui314/mold)
  - [rui314/mold Releases (`v3.0.0`, `v2.42.x`)](https://github.com/rui314/mold/releases)
  - [ASPLOS '27 Paper: "mold: A Massively Parallel Linker" (`arXiv:2608.23228`)](https://arxiv.org/abs/2608.23228)
  - [wild-linker/wild Releases (Oct 23, 2026)](https://github.com/wild-linker/wild/releases/)

## Executive Summary

On October 5, 2026, Rui Ueyama shipped **`mold 3.0.0`**, completing the full rewrite of the high-speed linker from C++20 to **Rust** (`2.42.1` was the final C++ release) ([rui314/mold Releases](https://github.com/rui314/mold/releases)). Designed as a drop-in replacement for `2.42.1` with parity in CLI flags, target architectures, and linking speed, `mold 3.0.0` also simplifies Nix/Cargo packaging by replacing CMake and `oneTBB` with Cargo, statically linked `mimalloc 3.5.3`, `zstd`, and `BLAKE3`, while carrying forward high-value ELF/Android features—**Android APS2 packed dynamic relocations**, **SFrame v3 async stack unwinding**, and **`--emit-relocs` BOLT preservation** ([rui314/mold Releases](https://github.com/rui314/mold/releases), [rui314/mold](https://github.com/rui314/mold)).

Paired with the August 2026 ASPLOS '27 architecture paper ([arXiv:2608.23228](https://arxiv.org/abs/2608.23228)) and the October 23, 2026 **`wild-linker/wild`** release ([wild Releases](https://github.com/wild-linker/wild/releases/)), late-2026 Rust-native linkers now give `developing-today/code` (`id`, `fleet`, `super`, `atlas`, Nix CI, and Android NDK `.so` builds) a clear, evidence-backed decision matrix.

## 1. mold 3.0.0 Architecture, Safety & Packaging Changes

- **Drop-In Rust Rewrite (Oct 5, 2026):** `mold 3.0.0` targets drop-in parity with `2.42.1` across 14+ Linux ELF targets (x86-64, i386, ARM32/AArch64, RISC-V 32/64, PowerPC 32/64, s390x, LoongArch 32/64, SPARC64, m68k, SH-4) plus **beta macOS (`ld64.mold`) and Windows** linking ([rui314/mold](https://github.com/rui314/mold), [rui314/mold Releases](https://github.com/rui314/mold/releases)).
- **Memory Safety on Malformed Inputs:** Where the C++ version could read out of bounds and segfault on corrupted `.o`/archive inputs, Rust bounds checks convert out-of-bounds reads into deterministic panics (process termination without memory corruption, though panics are still fatal exits rather than recoverable diagnostics) ([rui314/mold Releases](https://github.com/rui314/mold/releases)).
- **Cargo Build & Dependency Shrink:**
  - CMake is removed; `mold 3.0.0` builds via `cargo build --release` (Rust `1.95+` for `3.0.0`; `main` / `cargo install mold` from crates.io requires Rust `1.99+` plus a C compiler) ([rui314/mold](https://github.com/rui314/mold), [rui314/mold Releases](https://github.com/rui314/mold/releases)).
  - Drops `oneTBB` completely. Statically links `mimalloc 3.5.3` by default (opt out via `--features system-allocator`), links system `zlib` when present, and includes `zstd` (`ZSTD_SYS_USE_PKG_CONFIG=1` to use system `zstd`) and `BLAKE3`.
  - `MOLD_TARGETS` is replaced by Cargo features; `MOLD_LIBDIR` overrides library install paths (e.g., `/usr/lib64`) so `mold -run` locates `mold-wrapper.so` ([rui314/mold Releases](https://github.com/rui314/mold/releases)).
- **Goal for 3.x:** Close remaining GNU `ld` linker-script compatibility gaps to enable adoption as a default Linux distribution linker ([rui314/mold Releases](https://github.com/rui314/mold/releases)).

## 2. Key ELF, Android & Profiling Features (`2.42` -> `3.0.0`)

| Feature                                                                      | Verified Behavior                                                                                                                                                                                                                                                                                                                                                                                   | Impact for `developing-today/code`                                                                                        |
| :--------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------ |
| **Android Packed Relocations (`--pack-dyn-relocs=android`, `android+relr`)** | Encodes dynamic relocations in Android's APS2 packed format, cutting dynamic relocation table size in Android binaries ([mold Releases](https://github.com/rui314/mold/releases)).                                                                                                                                                                                                                  | Directly trims `.so` / APK payload sizes for `id` Android JNI/UniFFI libraries.                                           |
| **SFrame v3 Unwinding (`.sframe` / `PT_GNU_SFRAME`)**                        | Parses `.sframe` sections emitted by GNU binutils `2.46+` (`--gsframe`), strips entries for functions dropped by `--gc-sections` or `--icf`, and rebuilds a sorted merged `.sframe` section + `PT_GNU_SFRAME` segment (including `-r`) ([mold Releases](https://github.com/rui314/mold/releases)).                                                                                                  | Enables compact, frame-pointer-free async stack unwinding in `perf`/Perfetto on Linux production hosts (`fleet`/`super`). |
| **Debug Compression & Temp Symbol Discarding**                               | `--compress-debug-sections` accepts explicit levels (e.g., `zstd:9`, `zlib:6`; defaults remain `zstd:3`, `zlib:1`). Discards compiler-internal `.L.*` symbols by default (matching `lld`, shrinking large debug binaries by a few percent; `--discard-none` restores old behavior) while preserving them under `-r` and `--emit-relocs` ([mold Releases](https://github.com/rui314/mold/releases)). | Keeps LLVM BOLT (`--emit-relocs`) pipelines intact while shrinking debug CI artifacts.                                    |

## 3. ASPLOS '27 Architecture Paper (`arXiv:2608.23228`) Benchmarks

In _"mold: A Massively Parallel Linker"_ (ASPLOS '27, pp. 642–656; submitted Aug 24, 2026), Rui Ueyama demonstrates that mold's speed comes from **decoupling input parsing from symbol resolution** so every major pass becomes a data-parallel loop over homogeneous arrays (concurrent hash maps for string merging, relaxed atomic bitwise-OR for relocation scanning, parallel mark with feeder queue for section GC, and monotonically converging parallel ICF) ([arXiv:2608.23228](https://arxiv.org/abs/2608.23228), [Sparse Notes Analysis](https://sparsenotes.com/posts/2026/08/papers/mold-massively-parallel-linker/)):

- **64-Core Threadripper 7980X (Ubuntu 24.04, 9 large programs):** `2.4–16.1x` faster than an LLVM `lld` baseline _even with mold's system-level tricks retrofitted_, and up to `112x` faster than GNU `ld` (e.g., TensorFlow's 9.9 GiB debug `.so` links in `3.23 s` vs. `lld`'s `52.16 s`) ([arXiv:2608.23228](https://arxiv.org/abs/2608.23228), [Sparse Notes Analysis](https://sparsenotes.com/posts/2026/08/papers/mold-massively-parallel-linker/)).
- **16-P-Core Apple M1 Ultra (Fedora Asahi Remix 42):** Advantage narrows to `1.7–12.6x`, confirming the gains come from multi-core scalability rather than single-thread constant factors; the ablation study confirms **no single pass dominates** ([Sparse Notes Analysis](https://sparsenotes.com/posts/2026/08/papers/mold-massively-parallel-linker/)).

## 4. Late-2026 Linker Matrix: `mold 3.0.0` vs. `wild` (Oct 23, 2026) vs. `rust-lld`

| Dimension                      | `mold 3.0.0` (Oct 5, 2026)                                                                                           | `wild-linker/wild` (Oct 23, 2026)                                                                                                                                                                                                | `rust-lld` (Rust default x86-64 Linux)                                |
| :----------------------------- | :------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------- |
| **Implementation & Packaging** | Rust (Cargo, `mimalloc 3.5.3`, `BLAKE3`, `zstd`, no `oneTBB`); prebuilt binaries + crates.io (`cargo install mold`). | Rust (`wild-linker/wild` org); embeddable as `libwild` with in-memory input/output files ([wild Releases](https://github.com/wild-linker/wild/releases/)).                                                                       | C++ (bundled inside `rustc` toolchain).                               |
| **Target Breadth**             | 14+ Linux ELF archs + beta macOS (`ld64.mold`) & Windows; Android APS2 packed relocs.                                | Linux ELF (incl. kernel modules, LoongArch64, ppc64le), **Wasm enabled by default** (no debug info yet), early macOS self-linking, 32-bit WIP ([wild Releases](https://github.com/wild-linker/wild/releases/)).                  | Broadest mature ELF/COFF/Mach-O/Wasm coverage.                        |
| **Thread & FS Tuning**         | Scales cleanly across 64+ cores (Threadripper 7980X benchmarks).                                                     | Caps default threads at **32** (`--threads` overrides) to avoid Linux per-inode mutex contention; avoids `mmap` on `btrfs`/`vfat` ([wild Releases](https://github.com/wild-linker/wild/releases/)).                              | Solid baseline; sequential symbol resolution limits 32+ core scaling. |
| **LTO & Linker Scripts**       | Broad ELF compatibility; closing remaining GNU `ld` script gaps in `3.x`.                                            | Linker-plugin LTO (Gold API, slow), expanded GNU linker scripts (`FILEHDR`, `PHDRS`, `AT`, `LOADADDR`, `SIZEOF_HEADERS`), proper ELF COMDAT (slight perf cost) ([wild Releases](https://github.com/wild-linker/wild/releases/)). | Native LLVM ThinLTO / FatLTO.                                         |

## 5. Concrete Recommendations for `developing-today/code`

1. **Standardize Dev & CI Linux Linking on `mold 3.0.0` (and Keep `rust-lld` for Release LTO):** `mold 3.0.0` removes the CMake/`oneTBB` Nix build friction while preserving `--emit-relocs` for LLVM BOLT and adding SFrame v3 unwinding for `fleet`/`super` Linux profiling.
2. **Test `--pack-dyn-relocs=android+relr` for `id` Android `.so` Builds:** Measure APK/AAR size reduction when linking Rust/JNI shared libraries with `mold 3.0.0` APS2 packed relocations against NDK `lld`.
3. **Track `libwild` for Embedded / Wasm Tooling:** Because `wild` enables Wasm linking by default and supports in-memory `libwild` linking, monitor it for Roc/Wasm build-tool embedding (keeping the 32-thread Linux inode-mutex cap and `btrfs`/`vfat` avoidance in mind on homelab Threadripper runners).

## Related Catalog Entries

- [mold 2.42.1 Rust Rewrite, `--emit-relocs` Fix vs. Wild & `rust-lld` 2026](./mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026.md)
- [Wild Linker & `libwild` 2025–2026: Default Wasm, Linker-Plugin LTO & vs. mold/lld](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
- [Rust 1.90–1.92: Default `rust-lld` on x86-64 Linux & Cargo Workspace Publish](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)
- [Cargo PGO and LLVM BOLT for Rust 2025–2026](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- [mimalloc v3.6.1–v3.7.2 Oct–Nov 2026 Refresh: MTE/PAC, Tiered `MI_SECURE` & WASI](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)
