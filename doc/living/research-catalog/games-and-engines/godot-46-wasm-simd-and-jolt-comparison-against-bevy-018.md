---
slug: godot-46-wasm-simd-and-jolt-comparison-against-bevy-018
title: "Comparing Godot 4.6 (Wasm SIMD, Jolt & Android 16 KB) vs. Bevy 0.18 for ROC Arcade Hosts"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - godot-44-to-46-2025-2026-jolt-physics-wasm-simd-android-16kb-and-uid-preloading-2026.md
---

# Comparing `Godot 4.6` (Wasm SIMD, `Jolt` & Android `16 KB`) vs. `Bevy 0.18` for `ROC Arcade` Hosts

## Starter Summary

Benchmarks [`Godot 4.4`–`4.6` (built-in `Jolt`, Wasm SIMD, Android `16 KB`, `UID` preloading)](godot-44-to-46-2025-2026-jolt-physics-wasm-simd-android-16kb-and-uid-preloading-2026.md) against `Bevy 0.18` (`wgpu`/WebGPU) for hosting `ROC Arcade` (`#28437`) cartridges.

## Key Questions for `r2` Promotion

1. **Browser Download & Boot Time**: Measure gzipped `wasm32` binary size and time-to-first-frame for a minimal 2D arcade shell in `Godot 4.6` vs. `Bevy 0.18` vs. raw `wgpu`.
2. **Roc FFI / Wasm Bridge**: Compare embedding a `Roc` `wasm32` cartridge inside Godot GDExtension vs. a Rust `Bevy` host.

## Primary Citations

- [Godot Engine — `Godot 4.5` & `4.6` Releases](https://godotengine.org/releases/4.5/)
