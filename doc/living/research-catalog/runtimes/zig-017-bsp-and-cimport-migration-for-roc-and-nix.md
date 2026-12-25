---
slug: zig-017-bsp-and-cimport-migration-for-roc-and-nix
title: "Tracking Zig 0.17 Build Server Protocol, ZLS Readiness & @cImport Removal for Roc & Nix"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - zig-016-to-017-std-io-build-server-protocol-fincremental-and-cimport-removal-2026.md
---

# Tracking `Zig 0.17` `Build Server Protocol`, `ZLS` Readiness & `@cImport` Removal for `Roc` & Nix

## Starter Summary

Tracks [`Zig 0.17.0` breaking changes (`@cImport` removal, BSP/`ZLS` break, `@bitCast` on `extern struct`)](zig-016-to-017-std-io-build-server-protocol-fincremental-and-cimport-removal-2026.md) for any Zig/Roc tooling in `developing-today/code`.

## Key Questions for `r2` Promotion

1. **ZLS BSP Status**: Check when `ZLS` regains full `Zig 0.17.1` IDE support via Build Server Protocol.
2. **Nix Pinning**: Pin `Zig 0.17.1` in `flake.nix` alongside `Roc 0.1.0`.

## Primary Citations

- [CoderCops — `Zig 0.17` Upgrade Guide (Oct 4, 2026)](https://blog.codercops.com/blog/zig-0-17-upgrade-guide-breaking-changes-2026)
