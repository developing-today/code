---
slug: bevy-018-ecs-relationships-and-webgpu-host-for-roc-arcade
title: "Evaluating a Thin Bevy 0.18 wgpu/WebGPU Host Shell for ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-018-ecs-relationships-immutable-components-gpu-driven-rendering-and-webgpu-2026.md
---

# Evaluating a Thin `Bevy 0.18` `wgpu`/WebGPU Host Shell for `ROC Arcade` (`#28437`)

## Starter Summary

Evaluates using [`Bevy 0.18` (`wgpu`/WebGPU, ECS Relationships, `bevy_ggrs`)](bevy-016-to-018-ecs-relationships-immutable-components-gpu-driven-rendering-and-webgpu-2026.md) solely as a cross-platform rendering/audio/input host while keeping game logic in pure Roc.

## Key Questions for `r2` Promotion

1. **Wasm Bundle Size**: Compare compressed `wasm32` binary size of a thin `Bevy 0.18` `wgpu` host vs. raw `wgpu` + `winit` or HTML5 Canvas2D.
2. **CRT Shader & Input Latency**: Measure frame-to-glass input latency on WebGPU vs. WebGL2 fallback.

## Primary Citations

- [Bevy Engine — `Bevy 0.16` Release Notes](https://bevy.org/news/bevy-0-16/)
