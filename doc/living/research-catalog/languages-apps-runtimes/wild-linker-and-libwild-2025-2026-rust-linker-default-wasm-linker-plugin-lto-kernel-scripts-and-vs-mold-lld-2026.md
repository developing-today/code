# `Wild` Linker (`wild-linker/wild`, `2025`–`Oct 2026`) & `libwild` vs. `mold` & `rust-lld`: Default Wasm Linking, Linker-Plugin LTO & Kernel-Scale Scripts

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b051`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Rust `1.90`–`1.92` Default `rust-lld` Linker on Linux](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)
  - [`rustc` 2026 Compiler Speedups & Cranelift/GCC Backends](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [Starter: `Wild` Linker CI & Dev Linking Eval vs. `rust-lld` and `mold`](./starter-wild-linker-ci-and-dev-linking-eval-vs-rust-lld-and-mold-for-developing-today-2026.md)

## 1. Executive Summary

Written in Rust by David Lattimore and moved to the [`wild-linker/wild`](https://github.com/wild-linker/wild/releases/) GitHub organization in May 2026, **Wild** is a high-speed, data-oriented ELF/Wasm linker designed to beat `mold` on edit-compile-link turnaround (author claims up to ~40% faster than `mold` on select benchmarks, discussed in [`mold#1520`](https://github.com/rui314/mold/discussions/1520)). Across May–October 2026, Wild graduated from an experimental Linux-only dev linker into a broadly capable toolchain component supporting **linker-plugin LTO**, **default Wasm linking**, **`libwild` in-memory library embedding**, `--gdb-index`, GOT-based RELR bitmap packing, and GNU linker scripts mature enough to link Linux kernel modules.

## 2. 2026 Feature & Engineering Evolution

Verified from [`wild-linker/wild` Releases](https://github.com/wild-linker/wild/releases/):

- **May 23, 2026**: Repo moved to `wild-linker/wild`; added **linker-plugin LTO** (compatible with the Gold/GNU `ld`/`mold` plugin API), enabling release LTO builds without falling back to `lld`.
- **August 3, 2026**:
  - **`libwild` In-Memory Linking**: Introduced a `FileSystem` abstraction (`#2267`) so host compilers/tools can embed `libwild` and link input/output files entirely in memory.
  - **`--gdb-index` & GOT-based RELR Bitmap Packing (`#2196`)**: Faster debugger startup and compact relative relocation tables.
  - **Filesystem `mmap` Guard**: Disabled `mmap` on output files residing on `btrfs` or `vfat` where kernel page-cache locking hurt link times.
- **October 23, 2026**:
  - **Wasm Enabled by Default**: Wild links WebAssembly binaries out-of-the-box (caveat: Wasm debug info is not yet supported).
  - **Kernel-Scale Linker Scripts**: Implemented `FILEHDR`, `PHDRS`, section attributes, `defsym` redefinition, and location-counter resolution (`#2314`, `#2342`, `#2350`, `#2435`), enabling Linux kernel module linking and nearing full Linux kernel support.
  - **Performance & Correctness Tuning**: Proper ELF COMDAT support (slight throughput cost for full correctness), hugepages enabled by default across filesystems (`#2508`), Btrfs `mmap` re-enabled on sufficiently new kernels (`#2509`), parallelized partial linking (`#2510`), and default thread cap at 32 (overridable via `--threads`). Active macOS port progress continues.

## 3. Comparative Matrix: `Wild` vs. `mold` vs. `rust-lld`

| Dimension                | `Wild` (Oct 2026)                                                                      | `mold`                                | `rust-lld` (Default in Rust `1.90+`)                           |
| :----------------------- | :------------------------------------------------------------------------------------- | :------------------------------------ | :------------------------------------------------------------- |
| **Implementation**       | Rust (`wild` CLI + embeddable `libwild`)                                               | C++                                   | C++ (LLVM)                                                     |
| **Wasm Linking**         | Enabled by default (Oct 2026; no Wasm DWARF yet)                                       | No (ELF-focused)                      | Full production Wasm + DWARF (`wasm-ld`)                       |
| **LTO & Linker Scripts** | Linker-plugin LTO + Linux kernel-module scripts                                        | Linker-plugin LTO + solid ELF scripts | Full ThinLTO/FatLTO + mature scripts                           |
| **Best Role**            | Ultra-fast local Rust/Linux dev linking & future embedded compiler linking (`libwild`) | Proven fast Linux CI/dev ELF linker   | Zero-config default for production release & cross/Wasm builds |

## 4. Failure Modes & Concrete Relevance to `developing-today/code`

- **Caveats**: Wasm debug info is not yet supported in Wild (Oct 2026), and macOS support is still in progress—keep `rust-lld` as the production/release default for `fleet`, Cloudflare Workers Wasm, and Nix derivations, while evaluating `wild` for local Linux/Threadripper incremental `cargo test` loops.
- **`libwild` for Roc / Language Toolchains**: In-memory `libwild` linking (`#2267`) is directly relevant to compiler projects (like Roc's toolchain or JIT/hot-reload hosts) seeking fast, zero-tempfile linking without shelling out to system `ld`.

## Living Roc Host ABI Cross-Reference

Roc host linking (`x64musl`, `arm64musl`, and Wasm targets) under `pkgs/id/` targets host platforms implementing the living Roc host ABI contracts audited at `44532836d5e3`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
