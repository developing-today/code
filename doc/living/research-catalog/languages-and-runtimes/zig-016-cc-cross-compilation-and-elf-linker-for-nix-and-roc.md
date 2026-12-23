---
slug: zig-016-cc-cross-compilation-and-elf-linker-for-nix-and-roc
title: "Evaluating Zig 0.16 zig cc & New ELF Linker for Nix Cross-Compilation and Roc Builds"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - zig-015-to-016-apr-2026-io-as-an-interface-new-elf-linker-llvm-21-musl-125-and-cimport-migration-2026.md
---

# Evaluating `Zig 0.16` `zig cc` & New ELF Linker for Nix Cross-Compilation and `Roc` Builds

## Starter Summary

Applies [`Zig 0.16.0` (`LLVM 21`, `musl 1.2.5`, new ELF linker, `I/O as an Interface`)](zig-015-to-016-apr-2026-io-as-an-interface-new-elf-linker-llvm-21-musl-125-and-cimport-migration-2026.md) to hermetic Nix cross-builds of C/Rust/Roc targets.

## Key Questions for `r2` Promotion

1. **Cargo `zigbuild` Pairing**: Verify `cargo-zigbuild` with `Zig 0.16` + `Rust 1.93` `musl 1.2.5` for `Fleet` & `Launchpad` release artifacts.
2. **Flake Pinning**: Pin `Zig 0.16` explicitly in Nix to avoid pre-`1.0` `0.17` breaking-change drift.

## Primary Citations

- [Zig Official — `0.16.0` Release Notes](https://ziglang.org/download/0.16.0/release-notes.html)
