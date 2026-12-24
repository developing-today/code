---
slug: godot-46-47-vulkan-mobile-and-android-xr-reference-shell
title: "Benchmarking Godot 4.6/4.7 Vulkan Mobile & Wayland fifo_v1 as an Arcade Host Reference"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md
---

# Benchmarking `Godot 4.6`/`4.7` `Vulkan Mobile` & `Wayland` `fifo_v1` as an Arcade Host Reference

## Starter Summary

Evaluates [`Godot 4.5.2+` / `4.6` / `4.7`](godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md) frame pacing (`Wayland` `fifo_v1`) and Android `Vulkan Mobile` stability as a benchmark reference for `#28437` ROC Arcade host shells.

## Key Questions for `r2` Promotion

1. **Input-to-Photon Latency**: Compare `Wayland` `fifo_v1` frame pacing against native `wgpu`/SDL3 hosts.
2. **Android Stability**: Track `Vulkan Mobile` crash rates vs. OpenGL Compatibility fallback on budget Android GPUs.

## Primary Citations

- [Godot Engine — Maintenance Release `Godot 4.5.2` (Mar 19, 2026)](https://godotengine.org/article/maintenance-release-godot-4-5-2/)
