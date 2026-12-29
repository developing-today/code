---
slug: linux-rust-profiling-samply-perf-bolt-pgo
title: "Rust Profiling & Binary Optimization Playbook (samply, perf, Frame Pointers, PGO & BOLT)"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-01"
related_items:
  - rust-performance-engineering-linker-pgo-readelf-btrfs-2026.md
---

# Rust Profiling & Binary Optimization Playbook (`samply`, `perf`, Frame Pointers, `PGO` & `BOLT`)

## Executive Summary

Performance work in Rust routinely fails in two predictable ways: optimizing a cold 1% slice (violating Amdahl's proportionality law) or trusting CLI flags without verifying the emitted binary (`readelf`). Building on our [2026 performance-engineering verification discipline](./rust-performance-engineering-linker-pgo-readelf-btrfs-2026.md) and _The Rust Performance Book_, this playbook standardizes a repeatable Linux/Nix/Cargo workflow for **`developing-today/code`**:

1. **Standard `[profile.profiling]`**: Inherit from `release` with `debug = "line-tables-only"` and `strip = false`, paired with `RUSTFLAGS="-C force-frame-pointers=yes"` for low-overhead, accurate stack unwinding without bloating binaries with full DWARF variable info.
2. **Sampling First (`samply` & `perf`)**: Use **`samply record`** for interactive Firefox Profiler flamegraphs and source-line attribution (no root needed on macOS or Linux with `perf_event_paranoid <= 1`), and **`perf record -g --call-graph fp`** for headless CI/Fleet servers and hardware PMU counters (L1/LLC cache misses, branch mispredicts, IPC).
3. **Guided Optimization (`cargo-pgo` + `LLVM BOLT`)**: Apply **Profile-Guided Optimization (`PGO`)** and post-link **`BOLT`** layout optimization selectively to hot long-running binaries (`id`, `super`, `roc` compiler/host) using representative workloads, verifying every step with `readelf` and pinned filesystems/hardware.

## Standard Cargo & Nix Profiling Configuration

### 1. Standardized `[profile.profiling]`

A live check of `developing-today/code`'s root `Cargo.toml` shows no standardized `[profile.profiling]` block yet. Add the following workspace profile so every crate (`id`, `super`, `launchpad`, ROC Arcade hosts) builds symbol-rich release binaries cleanly:

```toml
[profile.profiling]
inherits = "release"
debug = "line-tables-only"
strip = false
```

- **Why `debug = "line-tables-only"`**: Preserves exact function names, inlined frames, and file:line mappings for `samply` and `perf` while avoiding the huge link-time and disk-space overhead of full DWARF variable/type tables (`debug = 2`).
- **Why `-C force-frame-pointers=yes`**: DWARF unwinding (`--call-graph dwarf`) copies kilobytes of stack per sample and frequently drops frames under heavy inlining or deep async futures; frame-pointer unwinding (`fp`) has minimal CPU overhead (<1–2% in typical workloads) and produces clean, high-frequency call stacks.

### 2. Verification-First Profiling Discipline

Drawing directly from `arXiv:2608.23228` (Aug 2026) and Efrain Garay's Sep–Oct 2026 Rust linker/benchmark studies:

- **Verify What Actually Executed (`readelf`)**: Before trusting any linker, PGO, or BOLT run, inspect the binary (`readelf -p .comment <bin>`, `readelf -S <bin>`) to confirm the intended linker (`lld`/`mold`/`wild`) and optimization pass actually ran. Passing `-C linker=clang` without `--ld-path` silently falls back to GNU `ld`.
- **Apply Amdahl's Proportionality Rule**: In `arXiv:2608.23228`, a `3.5x` speedup on the output-copy pass (`0.82 s → 0.24 s`) cut total Firefox debug link time by **39%** (`1.46 s → 0.89 s`) in parallel `mold`, whereas the identical change in mostly sequential `lld` yielded only **3.8%** (`7.04 s → 6.77 s`). Profile end-to-end first and attack the dominant wall-clock stage.
- **Pin Filesystem & Hardware Confounders**: Re-running identical benchmarks on `btrfs` vs `ext4`/`tmpfs` reversed the `Wild` vs `mold` winner (Oct 27, 2026); keep comparative benchmarks on the same filesystem, CPU governor (`performance`), and real silicon (never QEMU emulation).

## Tooling & Optimization Pipeline Matrix

| Stage / Tool                | Mechanism                                                                                                              | Primary Use Case                                                                   | Key Trade-Offs & Pitfalls                                                                            |
| :-------------------------- | :--------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- |
| `samply record`             | Sampling profiler emitting Firefox Profiler UI                                                                         | Local interactive flamegraphs, async/inlined call trees, source-line hot spots     | Requires `kernel.perf_event_paranoid <= 1` on Linux; sampling skews very short (<10 ms) runs         |
| `perf stat` / `perf record` | Linux kernel PMU counters + call-graph sampling (`fp` or `lbr`)                                                        | Headless `Fleet` servers, IPC, branch mispredictions, LLC cache-miss attribution   | Requires `CAP_PERFMON` or adjusted `perf_event_paranoid`; `dwarf` unwind bloats `perf.data`          |
| `cargo-pgo` (`PGO`)         | Instruments binary (`-C profile-generate`), merges `.profdata` via `llvm-tools-preview`, recompiles (`-C profile-use`) | Inlining, branch layout, and hot/cold splitting on `id` codecs, `super`, and `roc` | Requires representative training workload; stale or unrepresentative profiles can regress cold paths |
| `cargo-pgo` + `LLVM BOLT`   | Post-link binary optimizer reordering basic blocks/functions from LBR/`perf` profiles (`--emit-relocs`)                | Large instruction-cache-bound binaries (`rustc`, `super`, complex engines)         | Linux x86_64/ARM64 ELF only; requires `--emit-relocs` linker flag and `llvm-bolt` in Nix devShell    |
| `-C target-cpu=native`      | Enables host ISA extensions (AVX2/AVX-512/NEON)                                                                        | Dedicated `Fleet`/homelab binaries built for known node CPUs                       | Breaks portability across heterogeneous CPUs; never ship in generic release artifacts                |

## Repeatable `cargo-pgo` + `BOLT` Workflow

1. **Prerequisites**: Install `cargo-pgo` and `rustup component add llvm-tools-preview` (or expose `llvmPackages.bintools` / `bolt` in the Nix flake devShell).
2. **Baseline & Profile**: Run `samply record -- target/profiling/<bin> <workload>` to confirm where CPU time actually goes (skip PGO/BOLT if I/O or lock contention dominates).
3. **PGO Pass**:
   - `cargo pgo build` → run realistic `id-codec` / `super` / `roc` benchmark suite → `cargo pgo optimize`.
   - Verify no silent fallback via `readelf` and compare wall-clock + `perf stat` IPC/branch-misses against baseline.
4. **Optional BOLT Pass (I-Cache-Bound Binaries)**:
   - `cargo pgo bolt build` (passes `-Clink-arg=-Wl,--emit-relocs`) → collect hardware LBR profile under representative load → `cargo pgo bolt optimize`.
   - Keep BOLT strictly for binaries where `perf stat` shows elevated `iTLB-load-misses` or `L1-icache-load-misses`.

## Failure Modes & Cross-Platform / Wasm / Android Implications

- **Over-Tuning Unrepresentative Microbenchmarks**: Training PGO/BOLT on synthetic Criterion loops rather than realistic end-to-end workloads can hurt production latency by misplacing cold error/network paths into hot cache lines.
- **Cross-Platform Split**:
  - **Linux (`x86_64`/`aarch64`)**: Full `samply` + `perf` + `cargo-pgo` + `BOLT` support.
  - **Android (`aarch64`)**: Use `simpleperf` (NDK) with `-C force-frame-pointers=yes` and `debug = "line-tables-only"`; PGO works with host-collected or device-pulled `.profraw` files, while `BOLT` is Linux ELF-centric.
  - **WebAssembly (`wasm32-unknown-unknown`)**: `perf`/`samply`/BOLT do not apply; profile with browser DevTools Performance traces, `twiggy` for `.wasm` size attribution, and `wasm-opt -Oz` / `-O3` passes.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - _The Rust Performance Book_ recommends `debug = "line-tables-only"` for profiling builds, `-C target-cpu=native` when portability is not needed, `samply` for interactive sampling, and `cargo-pgo` (requiring `llvm-tools-preview`) to orchestrate PGO and BOLT.
  - `arXiv:2608.23228` (Aug 24, 2026) verified Amdahl's proportionality law on Firefox debug linking (`mold` `1.46 s → 0.89 s` / `-39%` vs `lld` `7.04 s → 6.77 s` / `-3.8%` from the same `3.5x` output-copy speedup).
  - Efrain Garay's Sep–Oct 2026 benchmarks verified that `-C linker=clang` without `--ld-path` silently invokes GNU `ld` (detectable via `readelf`) and that switching filesystems (`btrfs`) flipped the `Wild` vs `mold` winner.
- **Vendor / Community Claims**:
  - Community `cargo-pgo` and `BOLT` guides commonly cite 5–20% throughput gains on CPU- and instruction-cache-bound Rust binaries, though real gains are highly workload-dependent.
- **Speculation & Open Benchmarks**:
  - Exact throughput lift from `cargo-pgo` + `BOLT` on `developing-today/code`'s `id-codec` and `super` hot loops has not yet been measured on local silicon and should be benchmarked via pinned `perf stat` runs once `[profile.profiling]` is added.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id` & `Super`**: Adding `[profile.profiling]` enables zero-friction `samply` flamegraphs on `id` sync/BLAKE3/QUIC codecs and `Super` edge routing loops before investing in PGO/BOLT.
- **`Roc` & ROC Arcade**: Separates host Rust runtime profiling (`samply`/`perf`) from `wasm32` cartridge profiling (`twiggy` + browser DevTools), preventing wasted optimization effort on cold host paths.
- **`Launchpad` & `Fleet`**: Bake `readelf` binary-signature checks and `perf stat` hardware-counter gates into `Launchpad` CI and `Fleet` Nix build pipelines so performance regressions and silent linker fallbacks are caught automatically.

## Primary Citations

- [The Rust Performance Book — Build Configuration (`debug = "line-tables-only"`, `cargo-pgo`, `target-cpu`)](https://nnethercote.github.io/perf-book/build-configuration.html)
- [arXiv `2608.23228` — `mold` Ablation Study & Amdahl Proportionality Rule (Aug 24, 2026)](https://arxiv.org/html/2608.23228v1)
- [Efrain Garay — Catching Benchmark Mirages (`readelf`, `-C linker=clang` & `btrfs`, Sep–Oct 2026)](https://efraingaray.com/en/blog/wild-vs-mold-rust/)
- [egg-solver — The Rust Performance Book Technique Audit (`samply`, `force-frame-pointers`, `cargo-pgo`, `BOLT`)](https://egg-solver.arhan.sh/docs/reference/inventories/perf-book-audit.html)
- [Companion Catalog Article — Rust & Linux Performance Engineering in 2026](./rust-performance-engineering-linker-pgo-readelf-btrfs-2026.md)
