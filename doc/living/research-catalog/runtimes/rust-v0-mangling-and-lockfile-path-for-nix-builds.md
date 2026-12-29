---
slug: rust-v0-mangling-and-lockfile-path-for-nix-builds
title: "Adopting Rust resolver.lockfile-path, build.warnings & v0 Demangling in Nix/CI Builds"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - rust-190-to-197-lld-default-v0-mangling-build-warnings-and-abi-lints-2026.md
---

# Adopting `Rust` `resolver.lockfile-path`, `build.warnings` & `v0` Demangling in Nix/CI Builds

## Starter Summary

Applies [`Rust 1.90`–`1.97` Cargo/LLD/`v0` mangling changes](rust-190-to-197-lld-default-v0-mangling-build-warnings-and-abi-lints-2026.md) to `developing-today/code`'s Nix and CI workflows.

## Key Questions for `r2` Promotion

1. **Read-Only Nix Builds**: Replace lockfile copy hacks with `resolver.lockfile-path`.
2. **Profiler Audit**: Verify `perf` / `samply` / crash demanglers handle `v0` symbols cleanly.

## Primary Citations

- [Rust Official Release Notes](https://doc.rust-lang.org/releases.html)
