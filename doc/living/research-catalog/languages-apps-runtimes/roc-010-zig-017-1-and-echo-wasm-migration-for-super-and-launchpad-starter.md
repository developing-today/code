---
title: "Roc 0.1.0, Zig 0.17.1 & `echo.wasm` Migration Checklist for `Super` and `Launchpad` (Starter)"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# Roc 0.1.0, Zig 0.17.1 & `echo.wasm` Migration Checklist for `Super` and `Launchpad` (Starter)

> **Status**: `r1` starter draft seeded from [Roc 0.1.0 (Nov 2026) & Zig 0.17.1 Compiler Rewrite Refresh](./roc-010-nov-2026-zig-compiler-rewrite-wasm-playground-and-platform-abi-refresh.md).

## Goal

Migrate `developing-today/code` Roc apps (`Super`, `Launchpad`, ROC Arcade) from floating nightlies to **Roc `0.1.0`** (`ee83568`) and **Zig `0.17.1`**, adopting header-level version pinning and checksum-verified `echo.wasm.zst` browser previews.

## Open Design Questions

- Run `roc format --migrate` across existing `.roc` files and verify all `Task` -> `!` effectful conversions and `Result.map_ok` updates.
- Verify compatibility between `0.1.0` platform hosts and our [Erased Callable Host ABI](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md) specs.
