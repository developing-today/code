---
slug: love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade
title: "Comparing LÖVE 12.0, Defold 1.12 & a Lean wgpu Host for ROC Arcade 2D Ergonomics"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md
---

# Comparing `LÖVE 12.0`, `Defold 1.12` & a Lean `wgpu` Host for `ROC Arcade` 2D Ergonomics

## Starter Summary

Applies [`LÖVE 12.0`'s Vulkan/Metal/compute-shader modernization and HiDPI/mobile edge cases](love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md) to benchmark 2D developer ergonomics for `ROC Arcade` (#28437).

## Key Questions for `r2` Promotion

1. **HiDPI & Windowing Contract**: Capture `LÖVE 12.0`'s DPI-scaling pitfalls (`#2155`, `#2264`) as explicit test cases for `ROC Arcade`'s host window layer.
2. **2D API Simplicity**: Map `LÖVE`'s minimal draw/audio/input callbacks onto `ROC Arcade`'s Roc platform API.

## Primary Citations

- [GitHub — `love2d/love` `12.0` Milestone](https://github.com/love2d/love/milestone/1)
