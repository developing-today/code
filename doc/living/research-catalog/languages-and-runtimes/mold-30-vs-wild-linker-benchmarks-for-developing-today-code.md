---
slug: mold-30-vs-wild-linker-benchmarks-for-developing-today-code
title: "Benchmarking mold 3.0/3.1 (Rust) vs. wild vs. Default lld on developing-today/code Workspaces"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-28"
related_items:
  - mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md
---

# Benchmarking `mold 3.0/3.1` (Rust) vs. `wild` vs. Default `lld` on `developing-today/code` Workspaces

## 1. Executive Summary & Positioning

For large Rust monorepos like `developing-today/code` (spanning `id`, `fleet`, `super`, `launchpad`, and `roc` host/game crates), the final link step frequently dominates the inner `cargo test` / `cargo build` edit-compile-run loop once `rustc` incremental codegen units are cached. Three modern linkers compete to replace GNU `ld` on Linux devShells and GitHub Actions CI:

- **LLVM `lld` (`rust-lld`)**: Rust `1.90+`'s default on `x86_64-unknown-linux-gnu`—mature, zero extra setup, full LTO and debug-info support, and a solid baseline.
- **`mold 3.0` / `3.1` (Rust Rewrite)**: Rewritten from C++ to Rust in `mold 3.0` (Oct 5, 2026) and expanded in `mold 3.1` (Dec 24, 2026) to support macOS and Windows alongside Linux—delivering unmatched cold-link parallelism and explicitly exploring incremental linking for `3.x` ([Phoronix Mold 3.0](https://www.phoronix.com/news/Mold-3.0-Released); [Phoronix Mold 3.1](https://www.phoronix.com/news/Mold-3.1-Linker)).
- **`wild` (`wild-linker/wild`)**: A Rust-native linker backed by the Rust Foundation's Rust Innovation Lab, targeting Linux (`x86-64`, `AArch64`, `RISC-V`, `LoongArch64`, `PPC64LE`) and **`wasm32`**, architected from day one around a 3-mode **incremental linking** design aimed at sub-10 ms edit-test cycles ([wild GitHub](https://github.com/wild-linker/wild); [Designing Wild's Incremental Linking](https://davidlattimore.github.io/posts/2024/11/19/designing-wilds-incremental-linking.html)).

## 2. Historical Evolution (2024–2026)

1. **`wild` Emerges as a Rust-First Incremental Linker (2024–2026)**: David Lattimore initiated `wild` in early 2024 to attack Rust warm build times, publishing a 3-mode incremental linking architecture (`non-incremental`, `initial-incremental` with padded output sections and `mmap`'d `.incr` state files, and `incremental-update` patching only modified `.rlib` codegen units in place). By 2026, `wild` added `wasm32` target support, optional direct LLVM LTO (`--features llvm-lto`, adding ~10 ms startup overhead when dynamically linked to LLVM), and Rust Innovation Lab sponsorship.
2. **`mold` Rewrites from C++ to Rust (`3.0` Oct 2026; `3.1` Dec 2026)**: Following `mold 2.42.1` (Sep 2026), Rui Ueyama shipped `mold 3.0` as a Rust rewrite aimed at making `mold` viable as the default `/usr/bin/ld` on Linux distributions while opening the door to a clean incremental-linking design ([Phoronix Mold Rust Rewrite](https://www.phoronix.com/news/Mold-Linker-In-Rust-Coming)). On December 24, 2026, `mold 3.1` extended Rust-based `mold` to macOS and Windows.

## 3. Architecture & Linking Mechanics

### 3.1 Cold-Link Parallelism (`lld` vs. `mold 3.x` vs. `wild`)

- **`mold 3.x`**: Maximizes multi-core data parallelism across symbol resolution, relocation scanning, and section copying; historically spawns/forks a background cleanup process (pass `--no-fork` when measuring true CPU time in benchmarks).
- **`wild`**: Uses fine-grained parallel symbol tables and avoids relocating unchanged sections in its planned incremental mode. Because Rust emits each dependency crate as an `.rlib` archive containing per-CGU object files, patching only the dirty CGU(s) inside `target/debug/<bin>` avoids rewriting tens of megabytes of unchanged dependency code on every `cargo test` edit.
- **LLVM `lld`**: Tightly integrated with `rustc` (`-C linker-flavor=gnu-lld`), supports ThinLTO/FatLTO and DWARF split-debuginfo without external plugins, and serves as the lowest-risk release/CI baseline.

### 3.2 Benchmark Protocol for `developing-today/code`

To produce reproducible numbers on Linux devShells and GitHub Actions CI without confounding `rustc` codegen time, isolate the link phase using `hyperfine` + `cargo build --timings` or `RUSTFLAGS="-Z time-passes"` (nightly) across three representative crates (`id-sync` test binary, `id` workspace CLI, and a `roc` host binary):

```toml
# .cargo/config.toml (Linux x86_64/aarch64 devShell override)
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
# Swap to `-fuse-ld=wild` (or `linker = "wild"` where supported) or omit for rust-lld
```

Key measurements to capture per linker (`lld`, `mold 3.x`, `wild`):

1. **Cold full link (`cargo test --no-run`)**: Wall time (ms), peak RSS (MB), and binary size (bytes).
2. **Warm 1-line edit link**: Touch a single leaf `.rs` file in `pkgs/id/crates/id-sync`, measure wall time of the final link invocation.
3. **Release ThinLTO link**: Verify correctness and wall time with `lto = "thin"`.
4. **Correctness & ELF Hygiene**: Verify `readelf -l` (`LOAD` segment alignment, especially `0x4000` / 16 KB for Android targets) and identical test-suite pass results.

## 4. Comparative Matrix: `lld` vs. `mold 3.0/3.1` vs. `wild`

| Dimension                   | LLVM `lld` (`rust-lld`)                         | `mold 3.0` / `3.1` (Rust)                                     | `wild` (`wild-linker`)                                                                                |
| --------------------------- | ----------------------------------------------- | ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **Implementation Language** | C++ (LLVM)                                      | Rust (rewritten in `3.0`, Oct 2026)                           | Rust (Rust Innovation Lab)                                                                            |
| **Platform Targets**        | Linux ELF, macOS Mach-O, Windows COFF, `wasm32` | Linux ELF (`3.0`), plus macOS & Windows (`3.1`, Dec 2026)     | Linux (`x86_64`, `aarch64`, `riscv`, `loongarch64`, `ppc64le`) + **`wasm32`**                         |
| **Cold Link Speed**         | Fast baseline                                   | Fastest (massive multi-core scaling)                          | Very fast (beats `lld` on many workloads, lower CPU peak than `mold`)                                 |
| **Incremental Linking**     | Not supported                                   | Under design exploration for `3.x`                            | Core architectural goal (`non-incremental`, `initial-incremental`, `incremental-update`; in progress) |
| **LTO Support**             | Native LLVM ThinLTO / FatLTO                    | GNU linker LTO plugin API                                     | GNU linker plugin API + optional `--features llvm-lto` (incl. `wasm32` bitcode)                       |
| **Nix / Packaging**         | Bundled with `rustc` (`1.90+`)                  | `pkgs.mold` (verify `3.0`/`3.1` channel bump in `flake.lock`) | `pkgs.wild` / `cargo install --locked wild-linker` / Nix flake                                        |

## 5. Failure Modes, Operational Risks & Edge Cases

1. **Incremental State Invalidation & Disk Growth**: `wild`'s incremental mode intentionally pads output sections and stores `mmap`'d `.incr` state files alongside `target/debug/<bin>`, increasing debug binary size and requiring automatic fallback to `initial-incremental` if linker flags change or a prior link was interrupted.
2. **ELF / Dynamic Relocation Parity**: Early linker releases occasionally lag on obscure ELF features (GNU `ifunc`, custom linker scripts, versioned symbols, or debug-info deduplication). Keep `rust-lld` as the release/production fallback while using `mold 3.x` / `wild` for fast dev/CI test iteration.
3. **Android 16 KB Page-Size Alignment**: Android `aarch64` shared libraries (`.so`) require 16 KB (`0x4000`) `PT_LOAD` alignment (`-z max-page-size=16384`). Always validate Android NDK builds with `llvm-readelf` regardless of host linker choice; stick to NDK's bundled `lld` for Android cross-links until `mold`/`wild` pass the repo's 16 KB ELF gate.
4. **Benchmarking Pitfall (`mold` Forking)**: Without `--no-fork`, `mold` returns control to the parent process while a forked child unmaps memory and exits, which can under-report CPU time in naive timing scripts.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `mold 3.0` (Rust rewrite) was released October 5, 2026, and `mold 3.1` (adding macOS and Windows support) was released December 24, 2026 ([Phoronix Mold 3.0](https://www.phoronix.com/news/Mold-3.0-Released); [Phoronix Mold 3.1](https://www.phoronix.com/news/Mold-3.1-Linker)).
  - `wild` supports Linux (`x86-64`, `AArch64`, `RISC-V`, `LoongArch64`, `PPC64LE`) and `wasm32`, supports experimental direct LLVM LTO via `--features llvm-lto`, and is backed by the Rust Foundation's Rust Innovation Lab ([wild GitHub](https://github.com/wild-linker/wild)).
  - `wild`'s published incremental-linking design defines three modes (`non-incremental`, `initial-incremental`, `incremental-update`) using `mmap`'d `.incr` state files to patch modified `.rlib` codegen units in place ([David Lattimore Blog](https://davidlattimore.github.io/posts/2024/11/19/designing-wilds-incremental-linking.html)).
- **Vendor / Author Claims (Requires Workspace Verification)**:
  - `mold 3.1` author benchmarks report `1.7x` faster linking than Apple's `ld` on Chromium (macOS), `4–5x` faster than `lld-link` on Chromium (Windows), and `4.5x` faster than Microsoft's `link.exe` on Godot (Windows) ([Phoronix Mold 3.1](https://www.phoronix.com/news/Mold-3.1-Linker)).
- **Speculation & Open Local Benchmarks**:
  - Exact `cargo test` wall-time savings on `developing-today/code`'s `id` and `fleet` crates across `rust-lld`, `mold 3.0/3.1`, and `wild` have not yet been measured inside this repo's Nix devShell and should be captured via a scripted `hyperfine` run before switching `.cargo/config.toml` defaults.

## 7. Cross-Platform, Wasm & Android Implications

- **Linux & macOS/Windows DevShells**: `mold 3.1`'s new macOS and Windows support makes it possible for the first time to standardize on a single Rust-written high-speed linker across Linux Threadripper homelab boxes, macOS laptops, and Windows CI runners.
- **WebAssembly (`wasm32`)**: `wild`'s native `wasm32` target (with `--features llvm-lto` for LLVM bitcode without plugins) is uniquely interesting for speeding up `id-explorer` and `Roc` Wasm bundle iteration.
- **Android**: Keep NDK `lld` with `-z max-page-size=16384` for Android `.so` artifacts to guarantee Play Store 16 KB ELF compliance.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` & `Fleet`**: Large multi-crate Rust workspaces with heavy proptest suites (`id-sync`, `id-store`, `id-caps`, `fleet`) generate dozens of test binaries per CI run; switching Linux devShells and CI test jobs to `mold 3.0/3.1` (and tracking `wild` incremental linking) directly cuts PR turnaround and local TDD latency.
- **`Roc`**: Native `Roc` host binaries and `wasm32` arcade builds can evaluate `wild` (`wasm32` + Linux) and `mold 3.1` (macOS/Linux/Windows) to shrink edit-run loops across the 298-game catalog.
- **`Launchpad` & `Super`**: Faster Nix devShell and CI link times reduce binary cache churn and unblock rapid iteration on Rust CLI/backend services without altering release-binary `lld` reproducibility.

## 9. Related Catalog Entries

- [`mold 3.0` (Rust Rewrite) vs. `lld` and `wild` High-Speed Linkers (2026)](mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md)

## 10. Primary Citations

- [Mold 3.0 High Speed Linker Released Following Rust Rewrite — Phoronix (Oct 5, 2026)](https://www.phoronix.com/news/Mold-3.0-Released)
- [Mold 3.1 High Speed Linker Now Supports macOS & Windows — Phoronix (Dec 24, 2026)](https://www.phoronix.com/news/Mold-3.1-Linker)
- [Mold High Speed Linker Being Rewritten In Rust — Phoronix (Sep 11, 2026)](https://www.phoronix.com/news/Mold-Linker-In-Rust-Coming)
- [`wild-linker/wild`: A Very Fast Linker for Linux and WebAssembly — GitHub](https://github.com/wild-linker/wild)
- [Designing Wild's Incremental Linking — David Lattimore (Nov 19, 2024)](https://davidlattimore.github.io/posts/2024/11/19/designing-wilds-incremental-linking.html)
- [Wild Linker March Update — David Lattimore (Mar 18, 2024)](https://davidlattimore.github.io/posts/2024/03/18/wild-linker-march-update.html)
