---
slug: mold-30-vs-wild-linker-benchmarks-for-developing-today-code
title: "Benchmarking mold 3.0 (Rust) vs. wild vs. Default lld on developing-today/code Workspaces"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md
---

# Benchmarking `mold 3.0` (Rust) vs. `wild` vs. Default `lld` on `developing-today/code` Workspaces

## Starter Summary

Benchmarks [`mold 3.0` (Rust rewrite) vs. `wild` vs. Rust `1.90+` default `lld`](mold-30-rust-rewrite-vs-lld-and-wild-high-speed-linkers-2026.md) on `developing-today/code` Linux devShells and GitHub Actions CI.

## Key Questions for `r2` Promotion

1. **Incremental Edit-Link Timing**: Measure `cargo test` and `cargo build` link phases on `id`/`fleet` crates across `lld`, `mold 3.0`, and `wild`.
2. **Nix Packaging**: Verify `mold 3.0` availability in `nixpkgs` and `.cargo/config.toml` Linux target flags.

## Primary Citations

- [Phoronix — `Mold 3.0` Released (Oct 5, 2026)](https://www.phoronix.com/news/Mold-3.0-Released)
