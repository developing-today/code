# Modern Parallel Linkers (2026): `wild` (`libwild`), `mold` & `rust-lld` Default on Linux

- **Slug**: `wild-rust-linker-libwild-mold-2026`
- **Category**: `software-tools`
- **Lane**: `lane-3 (languages-apps-runtimes)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [`libwild` In-Memory Linking Library](./libwild-in-memory-linker-api.md)
  - [Zig 0.16.0 Colorless `std.Io` & Self-Hosted Linker](./zig-016-colorless-std-io-self-hosted-linker.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Executive Summary & 2025–2026 Linker Landscape

Linking is often the single largest serial bottleneck in Rust incremental edit-compile-test loops. Between September 2025 and October 2026, three developments reshaped Rust and C/C++ linking:

1. **Rust `1.90.0` Enabled `rust-lld` by Default on `x86_64-unknown-linux-gnu` (Sep 2025)**: Out-of-the-box Linux Rust builds finally dropped GNU `ld` in favor of LLVM's parallel `lld`, cutting baseline link times with zero `.cargo/config.toml` tweaks.
2. **`wild` (`github.com/wild-linker/wild`) Reached Multi-Platform & `libwild` Maturity (May–Oct 2026)**: David Lattimore's Rust-written parallel linker moved to the `wild-linker` GitHub org, enabled **Wasm linking by default** (Oct 2026, debug info pending), added **linker-plugin LTO** (Gold/GNU ld/mold plugin API, May 2026), expanded GNU linker scripts enough to link **Linux kernel modules** (nearing full Linux kernel linking), achieved **macOS self-hosting**, and exposed **`libwild`** with **in-memory input/output linking** (Aug 2026).
3. **`mold` Formal Architecture Publication (Aug 2026)**: Rui Ueyama's `mold` paper (`arXiv:2608.23228`) documented its massively parallel ELF linking algorithms and contrasted its design against Rust's `wild`.

## 2. Architecture, OS Contention & Filesystem Gotchas

| Linker                          | Language   | Strengths (Verified 2026)                                                                                            | Notable Limitations & Gotchas                                                                                                |
| :------------------------------ | :--------- | :------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- |
| **`rust-lld`**                  | C++ (LLVM) | Default on `x86_64-unknown-linux-gnu` since Rust `1.90.0`; rock-solid ELF/Mach-O/PE/Wasm/LTO parity                  | Slower than `mold`/`wild` on very large binaries; no incremental ELF patching yet.                                           |
| **`wild`** (`wild-linker/wild`) | Rust       | Ultra-fast parallel ELF + Wasm (default Oct 2026) + `libwild` in-memory API + Gold LTO plugin + Linux kernel modules | Wasm debug info not yet supported; macOS port still experimental (not default yet); LTO plugin path is slow for mixed C/C++. |
| **`mold`**                      | C++        | Mature, battle-tested massively parallel ELF linker (`arXiv:2608.23228`)                                             | Linux/ELF only (commercial `sold` for macOS); no in-process Rust library API.                                                |

### Verified Kernel & Filesystem Bottlenecks (Wild Oct/Aug 2026 Releases)

- **Linux Per-Inode Mutex Thread Cap**: On high-core-count CPUs (e.g., 64+ thread Threadripper hosts), spawning unbounded linker threads writing to the same output file triggers severe kernel contention on Linux's per-inode mutex. `wild` (Oct 2026) explicitly **caps default threads at 32** (override via `--threads`) to avoid performance cliffs.
- **Filesystem `mmap` & `fallocate` Pitfalls**: `wild` uses `fallocate` + hugepages on **`ext4`/`xfs`** (`#2468`) for peak throughput, while explicitly **disabling output-file `mmap` on `btrfs` and `vfat`** (Aug 2026) due to pathological CoW/page-fault overhead—recommending `ext4`/`xfs`/`tmpfs` for build directories whenever possible.

## 3. Cross-Platform, Wasm & Android Implications

- **Wasm Linking**: `wild` (Oct 2026) now links WebAssembly binaries out of the box, offering a pure-Rust alternative to `wasm-ld` for fast local iteration (use `wasm-ld` for release builds needing full DWARF debug info).
- **Multi-Arch Linux & Cross-Targets**: `wild` supports `x86_64`, `aarch64`, `riscv64` (`.riscv.attribute`), `loongarch64`, `ppc64le`, and initial 32-bit targets.

## 4. Relevance to `developing-today/code` (`Fleet`, Homelab Threadripper, Nix, Roc)

- **Threadripper Homelab Build Tuning**: Keep `target/` and Nix build sandboxes on `ext4`/`xfs`/`tmpfs` (never `btrfs`), and adopt `wild` (with its 32-thread cap) or `mold` in local dev shells while keeping `rust-lld` (Rust `1.90+` default) for deterministic Nix release derivations.
- **Embedding `libwild` in Tooling**: `libwild`'s in-memory input/output API ([see starter draft](./libwild-in-memory-linker-api.md)) is directly relevant to fast single-process Rust/Roc/Wasm compiler pipelines that want to avoid spawning external linker subprocesses.

## 5. Primary Citations & Links

- [Rust Release Notes — `rust-lld` Default on `x86_64-unknown-linux-gnu` (`1.90.0`)](https://doc.rust-lang.org/beta/releases.html)
- [Wild Linker Releases (`wild-linker/wild`, May–Oct 2026)](https://github.com/wild-linker/wild/releases/)
- [`mold: A Massively Parallel Linker` (`arXiv:2608.23228`, Aug 2026)](https://arxiv.org/html/2608.23228v1)
