# `libwild` — In-Memory Rust Linking Library for Compilers & Toolchains

- **Slug**: `libwild-in-memory-linker-api`
- **Category**: `software-tools`
- **Lane**: `lane-3 (languages-apps-runtimes)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Related Items**:
  - [Wild Rust Linker (`libwild`), `mold` & `rust-lld`](./wild-rust-linker-libwild-mold-2026.md)
  - [Nix Rust Linker Audit (`rust-lld`, `mold`, `wild`)](./nix-rust-linker-audit-rust-lld-mold-wild.md)
  - [Roc Programming Language & Platform Architecture](./roc.md)
  - [Roc 0.1 Zig Compiler & Platform ABI for ROC Arcade](./roc-0-1-zig-compiler-platform-abi-for-roc-arcade.md)

## 1. Executive Summary

Starting with **`wild` `0.10.0`** (August 4, 2026) and matured in **`wild` `0.11.0`** (October 23, 2026), the `wild-linker/wild` project (supported by the Rust Foundation's Rust Innovation Lab) exposed **`libwild`** as an embeddable Rust library capable of accepting **input object files and emitting output binaries purely in memory**. By keeping linking inside the host compiler or build-runner process, `libwild` eliminates subprocess fork/exec overhead, temporary `.o`/`.rlib` filesystem writes, and kernel VFS/inode contention (which `wild` `0.11.0` explicitly worked around on Linux by capping default threads to 32 and disabling `mmap` output on `btrfs`/`vfat` in `0.10.0`). With **WebAssembly (`wasm32`) linking enabled by default in `0.11.0`** (debug info still pending) alongside Linux ELF (`x86-64`, `AArch64`, `RISC-V`, `LoongArch64`, initial `PPC64LE`) and early Mach-O support, `libwild` is a compelling in-process linking candidate for Rust/Roc build runners, hot-reload dev servers, and single-binary toolchains—though incremental linking itself remains on the roadmap rather than shipped.

## 2. Architecture, History & Evolution

1. **Design Philosophy**: Created by David Lattimore, `wild` was architected from the ground up in Rust for iterative edit-compile-link loops, with a long-term goal of true **incremental linking** (patching existing output binaries in place) while also competing with `mold` and `lld` on cold non-incremental link speed.
2. **Release Progression (`2025–2026`)**:
   - **`0.8.0` (Jan 16, 2026)**: Added SFrame support, `LoongArch64`, and parallel throughput tuning.
   - **`0.9.0` (May 23, 2026)**: Added the GNU/Gold/mold **linker-plugin API** for LTO (mostly for C/C++ and mixed-language builds, though plugin-based LTO is intentionally slower than non-LTO dev links) and broadened platform coverage.
   - **`0.10.0` (Aug 4, 2026)**: Introduced **in-memory input and output file support in `libwild`**, `--gdb-index`, initial 32-bit support, expanded Wasm linking, and a mitigation avoiding `mmap` on output files residing on `btrfs` or `vfat`.
   - **`0.11.0` (Oct 23, 2026)**: Enabled **WebAssembly (`wasm32`) linking by default** (without DWARF/debug info yet), expanded GNU linker script support (`FILEHDR`, `PHDRS`, section attributes, `defsym` redefinitions) enough to link Linux kernel modules, progressed the macOS Mach-O port to self-hosting (`wild` links itself on macOS), implemented proper ELF `COMDAT` handling, and capped default worker threads at 32 (`--threads` overrides) to avoid Linux per-inode mutex contention.
3. **Companion Ecosystem**: The `wild-linker` org also publishes [`linker-layout`](https://lib.rs/crates/linker-layout) (`0.11.0`, Oct 24, 2026) to serialize linker section/symbol layout metadata for differential verification tools such as `linker-diff`.

## 3. Mechanics & In-Memory Linking Pipeline

### Subprocess Linker vs. Embedded `libwild`

Traditional compiler drivers (`rustc`, `clang`, `roc`) emit relocatable `.o` objects to disk, serialize command-line arguments (or `@response` files), `fork`/`exec` an external linker binary (`ld`, `lld`, `mold`, `wild`), which then opens/mmaps every input archive and writes a new output file back to disk before the OS tears down the process.

Embedding `libwild` collapses the boundary:

1. **In-Memory Input Buffers**: Codegen backends (Cranelift, LLVM, or custom compiler emitters) hand byte slices / in-memory file handles directly to `libwild` without flushing transient `.o` files to `/tmp` or `target/`.
2. **Parallel Symbol Resolution & Relocation**: `libwild` runs its parallel Rayon-style symbol resolution, ELF `COMDAT` / GC-sections pass, layout computation, and relocation patching inside the caller's address space.
3. **In-Memory Output Buffer**: The linked ELF or Wasm binary is materialized directly into an in-memory buffer—ready to be passed immediately to a Wasm runtime (`wasmtime`, browser WebSocket hot-reload), `memfd_create` on Linux, or streamed over HTTP/IPC without touching `btrfs`/`vfat`/overlayfs.
4. **Optional Direct LLVM LTO (`--features llvm-lto`)**: Beyond the Gold linker-plugin API, `wild` supports experimental direct LLVM LTO (also enabling LTO for WebAssembly LLVM bitcode inputs without a plugin), at the cost of dynamically linking LLVM (~10 ms extra startup overhead for the CLI binary).

## 4. Trade-Offs, Failure Modes & Benchmarks

| Linker / Mode                 | Primary Language & Model                          | Wasm (`wasm32`)                     | In-Memory Library API                           | LTO Support                             | Notable Caveats (Late 2026)                                                                |
| ----------------------------- | ------------------------------------------------- | ----------------------------------- | ----------------------------------------------- | --------------------------------------- | ------------------------------------------------------------------------------------------ |
| **`libwild` (`0.11.0`)**      | Rust, embeddable crate                            | Default enabled (no debug info yet) | Yes (in-memory inputs & outputs since `0.10.0`) | Linker plugin + experimental `llvm-lto` | Incremental linking not yet implemented; Mach-O not default; `COMDAT` added minor overhead |
| **`wild` CLI (`0.11.0`)**     | Rust, standalone binary                           | Default enabled                     | N/A (subprocess)                                | Same as `libwild`                       | Default threads capped at 32 for Linux inode mutex; avoids `mmap` on `btrfs`/`vfat`        |
| **`rust-lld` (`Rust 1.90+`)** | C++ (LLVM), bundled default on `x86_64-linux-gnu` | Mature (`wasm-ld`)                  | No stable Rust library API                      | Full ThinLTO / FatLTO                   | Zero-config baseline on Linux; heavier C++/LLVM dependency if embedded                     |
| **`mold`**                    | C++ (moving toward Rust in v3 discussions)        | Limited / ELF-focused               | No embeddable Rust crate                        | Linker plugin                           | Very fast cold ELF link; external subprocess only                                          |

### Key Failure Modes & Gotchas

1. **Filesystem Contention Still Matters for Hybrid Disk+Memory Flows**: When `libwild` reads system `.a`/`.so` libraries (e.g., `libc`, `libm`, prebuilt `.rlib`s) from disk while only the user's crate is in memory, Linux VFS per-inode mutexes can still bottleneck high-core-count machines (>32 threads) unless thread count is bounded (`<= 32`) and `btrfs`/`vfat` build dirs are avoided.
2. **Wasm Debug Info Gap**: `wild` `0.11.0` links `wasm32` by default, but **Wasm debug info is not yet supported**. Dev servers requiring source-mapped browser stack traces or DWARF Wasm debugging must still fall back to `wasm-ld` (`lld`) until debug sections land.
3. **Non-Incremental Today**: Despite Wild's founding motivation, incremental linking is explicitly **not yet implemented** in `0.11.0`; speedups come from parallelism, cache-friendly data structures, and (via `libwild`) eliminating process spawn + disk I/O.
4. **API Stability**: `libwild` and `linker-layout` are pre-1.0 (`0.10.0` → `0.11.0` breaking releases), so embedding `libwild` in a compiler or dev runner requires pinning exact crate versions and wrapping it behind an internal linker trait.
5. **macOS / Windows Gaps**: Mach-O can self-host `wild` as of `0.11.0` but is not enabled by default; Windows PE/COFF is not listed among supported targets, meaning cross-platform tools must keep `lld` as a fallback backend.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux (`x86-64`, `AArch64`, `RISC-V`, `LoongArch64`, `PPC64LE`)**: First-class target for `libwild`, including Nix sandboxes and homelab Threadripper/ARM64 builders where `wild-linker` binaries ship for both `gnu` and `musl` (~3.3–3.8 MB tarballs).
- **WebAssembly (`wasm32`)**: Because `libwild` `0.11.0` links `wasm32` in memory without invoking `wasm-ld`, a Rust-based dev server or `ROC Arcade` cartridge bundler can compile and link small-to-medium Wasm modules directly into an HTTP/WebSocket hot-reload response buffer—ideal for sub-second iteration when debug symbols are not required.
- **Android**: Android NDK targets ELF (`aarch64-linux-android`, `armv7`), which aligns with `wild`'s `AArch64` ELF backend, but Android's strict 16 KB page-size alignment (`-z max-page-size=16384`) and Bionic/NDK linker-script quirks must be verified with `linker-diff` before replacing `lld` in release APKs.

## 6. Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - `wild` `0.10.0` (August 4, 2026) introduced in-memory input and output file support for `libwild`, `--gdb-index`, and avoided `mmap` on output files on `btrfs`/`vfat` ([GitHub Releases `wild-linker/wild`](https://github.com/wild-linker/wild/releases/), [Phoronix Wild 0.10](https://www.phoronix.com/news/Wild-Linker-0.10)).
  - `wild` `0.11.0` (October 23, 2026) enabled Wasm (`wasm32`) linking by default (without debug info yet), added linker-script `FILEHDR`/`PHDRS`/section attributes/redefinition support sufficient for Linux kernel modules, implemented proper ELF `COMDAT` support, capped default threads at 32 to avoid Linux per-inode mutex contention, and reached macOS self-hosting behind a non-default feature ([GitHub Releases `wild-linker/wild`](https://github.com/wild-linker/wild/releases/)).
  - Supported architectures/platforms listed in the upstream README: Linux `x86-64`, `AArch64`, `RISC-V` (`riscv64gc`/`riscv32gc`), `LoongArch64`, initial `PPC64LE`, and `WebAssembly` (`wasm32`), plus experimental `--features llvm-lto` (~10 ms startup overhead when dynamically linking LLVM) and Rust Foundation Rust Innovation Lab backing ([`wild-linker/wild` README](https://github.com/wild-linker/wild)).
  - Incremental linking is explicitly not yet implemented ([`wild-linker/wild` README](https://github.com/wild-linker/wild)).
- **Vendor Claims (Upstream-Reported, Not Locally Re-Measured)**:
  - Upstream benchmark suites cover Ryzen 9 9955HX (16-core/32-thread ELF & Wasm), Raspberry Pi 5 (ELF), and Mac Mini (Mach-O), reporting competitive non-incremental speed and `btrfs`/`vfat` regressions mitigated by avoiding `mmap` ([`wild-linker/wild` README](https://github.com/wild-linker/wild), [GitHub Releases](https://github.com/wild-linker/wild/releases/)).
  - Dynamic LLVM linking for `--features llvm-lto` adds ~10 ms CLI startup overhead ([`wild-linker/wild` README](https://github.com/wild-linker/wild)).
- **Speculation / Open Local Verification**:
  - End-to-end millisecond latency delta of in-memory `libwild` vs. subprocess `wild` / `rust-lld` / `wasm-ld` on `developing-today/code` crates and `ROC Arcade` Wasm cartridges has **not** been measured locally yet.
  - Compatibility of `libwild` ELF output with Android 16 KB page alignment and `Roc`'s Zig compiler platform ABI requires targeted integration tests.

## 7. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Roc` & `ROC Arcade` (`#28315`, `#28437`)**: `Roc`'s platform-host separation links small pure application modules against prebuilt host platforms. Embedding `libwild` in a Rust build runner or `ROC Arcade` cartridge watcher could link `wasm32` or Linux ELF cartridges purely in memory for rapid hot-reload—falling back to `wasm-ld` only when Wasm DWARF debug info is requested.
- **`id` & `Launchpad`**: Fast local dev loops for `id` (Rust + Wasm) can use `wild` `0.11.0` via `.cargo/config.toml` on Linux today (see [`nix-rust-linker-audit-rust-lld-mold-wild.md`](./nix-rust-linker-audit-rust-lld-mold-wild.md)) while evaluating `libwild` for any future in-process plugin/Wasm compiler service.
- **`Super` & `Fleet`**: On the Threadripper homelab `Fleet` cluster (high core count Linux hosts), `wild` `0.11.0`'s 32-thread default cap and `btrfs` `mmap` avoidance directly prevent the inode-lock scaling cliffs seen on 64+ thread machines, making it a strong candidate for Nix/Rust CI runners once verified against `rust-lld`.

## 8. Primary Links

1. [GitHub — `wild-linker/wild` Repository & Architecture Overview](https://github.com/wild-linker/wild)
2. [GitHub — `wild-linker/wild` Releases (`0.9.0`–`0.11.0`, May–Oct 2026)](https://github.com/wild-linker/wild/releases/)
3. [Phoronix — Wild Linker 0.10 Released With GDB Index Support, Btrfs Mitigation & `libwild` In-Memory Files (Aug 4, 2026)](https://www.phoronix.com/news/Wild-Linker-0.10)
4. [Lib.rs — `linker-layout` Crate (`wild-linker`, `0.11.0`, Oct 24, 2026)](https://lib.rs/crates/linker-layout)
