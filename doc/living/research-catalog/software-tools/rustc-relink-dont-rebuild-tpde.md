---
slug: rustc-relink-dont-rebuild-tpde
title: "rustc Fast-Builds: Relink Don't Rebuild (RDR), TPDE Debug Codegen & Parallel Frontend"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - rust-190-to-1100-fast-builds-wild-linker-2026.md
---

# `rustc` Fast-Builds: Relink Don't Rebuild (RDR), TPDE Debug Codegen & Parallel Frontend

## Starter Summary

The [2026 Rust Fast-Builds Roadmap](rust-190-to-1100-fast-builds-wild-linker-2026.md) pairs nightly's **parallel frontend** (enabled Nov 16, 2026) with **Relink Don't Rebuild (RDR)** (skipping downstream crate rebuilds when only private bodies change) and an experimental **TPDE** backend for fast debug compilation alongside `rustc_codegen_cranelift`.

## Key Questions for `r2` Promotion

1. **TPDE vs. Cranelift Debug Speed**: Compare compile speed and runtime debug-build performance of TPDE vs. `rustc_codegen_cranelift` vs. LLVM `-O0`.
2. **RDR Workspace Impact**: Determine which workspace crate-graph patterns in `developing-today/code` unlock the biggest RDR rebuild wins.

## Primary Citations

- [Rust Project Goals 2026: Fast Builds Roadmap](https://goals.rust-lang.org/2026/roadmap-fast-builds.html)
