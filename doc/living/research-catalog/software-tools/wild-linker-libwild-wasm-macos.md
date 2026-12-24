---
slug: wild-linker-libwild-wasm-macos
title: "wild-linker/wild & libwild In-Memory Linking for Rust, Wasm, and Multi-Crate Workspaces"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - rust-190-to-1100-fast-builds-wild-linker-2026.md
---

# `wild-linker/wild` & `libwild` In-Memory Linking for Rust, Wasm, and Multi-Crate Workspaces

## Starter Summary

[`wild-linker/wild`](rust-190-to-1100-fast-builds-wild-linker-2026.md) (Oct 23, 2026 release) is a Rust-native fast/incremental linker supporting Linux ELF (including kernel modules), default-on Wasm linking (no debug info yet), self-linking macOS builds, and an embeddable **`libwild`** library for in-memory linking.

## Key Questions for `r2` Promotion

1. **Threadripper Benchmark vs. `lld`/`mold`**: Measure cold and incremental link times for `developing-today/code`'s Rust workspace under `wild` (`--threads=32` default), `lld`, and `mold` on ext4/xfs.
2. **Nix & Wasm Integration**: Verify Nix packaging for `wild` and track when Wasm debug info (`DWARF`) lands.

## Primary Citations

- [wild-linker/wild Releases (Oct 23, 2026)](https://github.com/wild-linker/wild/releases/)
