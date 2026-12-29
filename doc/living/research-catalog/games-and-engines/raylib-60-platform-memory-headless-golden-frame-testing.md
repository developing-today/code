---
slug: raylib-60-platform-memory-headless-golden-frame-testing
title: "Using raylib 6.0 PLATFORM_MEMORY Software Framebuffer for Headless Golden-Frame Arcade CI"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md
---

# Using `raylib 6.0` `PLATFORM_MEMORY` Software Framebuffer for Headless Golden-Frame Arcade CI

## Starter Summary

Evaluates [`raylib 6.0`'s built-in CPU software renderer + `PLATFORM_MEMORY` framebuffer](raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md) for deterministic, zero-GPU visual regression tests in `#28437` ROC Arcade CI.

## Key Questions for `r2` Promotion

1. **Determinism**: Verify bit-identical PNG dumps across x86-64 Linux and ARM64 macOS/Nix builders.
2. **Nix Packaging**: Package `raylib 6.0` with `-DSUPPORT_*=0` minimal flags.

## Primary Citations

- [GitHub — `raysan5/raylib` Releases (`6.0` `PLATFORM_MEMORY`)](https://github.com/raysan5/raylib/releases)
