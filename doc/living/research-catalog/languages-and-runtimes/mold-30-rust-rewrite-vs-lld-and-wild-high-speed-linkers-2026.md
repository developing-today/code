---
slug: mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026
title: "mold 3.0 (Oct 5, 2026, Rewritten in Rust 1.95+) vs. LLVM lld (Default in Rust 1.90+ Linux) & wild High-Speed Linkers"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - mold-30-vs-wild-linker-benchmarks-for-developing-today-code.md
---

# `mold 3.0` (Oct 5, 2026, Rewritten in Rust `1.95+`) vs. `LLVM lld` (Default in Rust `1.90+` Linux) & `wild` High-Speed Linkers

## Summary

On **October 5, 2026**, Rui Ueyama released **`mold 3.0`**, completing a full **Rust rewrite** of the ultra-fast ELF linker (requiring **Rust `1.95+`** and dropping its previous C++ toolchain dependencies)—joining **LLVM `lld`** (enabled by default for Linux targets since **Rust `1.90.0`**) and **`wild`** (Rust's incremental linker) to eliminate link-time bottlenecks on large multi-crate Rust workspaces and high-core-count machines like 64-core AMD Threadripper servers.

## Architecture & Evolution

- **`mold 3.0` (Oct 5, 2026)**:
  - Rewritten in **Rust** (MSRV `1.95`), built with Cargo, supporting `x86-64`, `i386`, `ARM 32/64`, `RISC-V 32/64`, `PowerPC 32/64`, `s390x`, `LoongArch 32/64`, `SPARC64`, `m68k`, and `SH-4`.
  - Integrates into Cargo via `rustflags = ["-C", "link-arg=-fuse-ld=mold"]` (with `clang` or modern `gcc`), `mold -run`, or GitHub Actions (`setup-mold`)—delivering major speedups even on 4-core CI runners.
- **Reproducible 2026 Linker Benchmark Suite (`lld` vs. `wild` vs. `mold`)**:
  - Upstream `rui314/mold` publishes a Zenodo-archived benchmark suite comparing `lld`, `wild`, and `mold` across 9 large debug and release programs on **AMD Ryzen Threadripper 7980X (64 cores, Ubuntu 24.04)** and **Apple M1 Ultra (16P cores, Fedora Asahi Remix 42)**.
- **Rust Toolchain Progress**:
  - `Rust 1.90.0` made `lld` the default Linux linker (cutting baseline link times dramatically without manual config), and `Rust 1.96.1` (Jun 25, 2026) / `1.97` continued shrinking incremental build times.

## Design Trade-Offs & Failure Modes

- **ELF-Only Scope (`mold` & `wild`)**: Both target Linux/ELF workflows; macOS (`ld64`/`lld`) and Windows (`lld-link`) require platform-specific linkers.
- **Release LTO & Debug Info Trade-Off**: `mold` shines on rapid debug/dev edit-link cycles; thin/fat LTO release builds are still dominated by LLVM codegen rather than final ELF linking.

## Cross-Platform, Wasm & Android Implications

- Directly accelerates Linux `x86_64` and `aarch64` builds in Nix devShells, Threadripper homelab runners, and GitHub Actions CI.

## Concrete Relevance to `developing-today/code`

- **Workspace Link Speed**: Benchmark **[`mold 3.0` vs. `wild` vs. default `lld` on `developing-today/code`](mold-30-vs-wild-linker-benchmarks-for-developing-today-code.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `mold 3.0` Rust rewrite released Oct 5, 2026 requiring Rust `1.95+`, 13+ supported ELF architectures, Zenodo benchmark suite (`lld`/`wild`/`mold` on Threadripper 7980X & M1 Ultra), and `Rust 1.90.0` default Linux `lld` + `Rust 1.96.1` (Jun 25, 2026) are verified from `phoronix.com`, `github.com/rui314/mold`, and `blog.rust-lang.org`.

## Primary Citations

- [Phoronix — `Mold 3.0` High-Speed Linker Released Following Rust Rewrite (Oct 5, 2026)](https://www.phoronix.com/news/Mold-3.0-Released)
- [GitHub — `rui314/mold`: A Modern Linker in Rust (`lld`/`wild`/`mold` Benchmark Suite)](https://github.com/rui314/mold)
- [Rust Programming Language Blog (`Rust 1.90.0` Linux `lld` Default & `1.96.1`)](https://blog.rust-lang.org/)
