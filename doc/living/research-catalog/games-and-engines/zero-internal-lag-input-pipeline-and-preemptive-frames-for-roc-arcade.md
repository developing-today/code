---
slug: zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade
title: "Designing a Zero-Internal-Lag Input Pipeline & Low-Swapchain Render Loop for #28437 ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - retroarch-runahead-preemptive-frames-vs-fpga-hardware-latency-2026.md
---

# Designing a Zero-Internal-Lag Input Pipeline & Low-Swapchain Render Loop for `#28437` ROC Arcade

## Starter Summary

Applies [input-latency findings from `RetroArch` and `Analogue Pocket`](retroarch-runahead-preemptive-frames-vs-fpga-hardware-latency-2026.md) to ensure `#28437` ROC Arcade games achieve `<16 ms` next-frame response without requiring CPU-heavy Run-Ahead.

## Key Questions for `r2` Promotion

1. **Frame Loop Order**: Enforce `wait_for_vblank_or_frame_delay -> poll_input -> step(Model, Input) -> render -> present` with `max_swapchain_images <= 2`.
2. **Latency Measurement**: Build a synthetic frame-counter + input-flash harness to verify 1-frame motion-to-photon response.

## Primary Citations

- [Libretro Docs — Input Latency Mitigation](https://docs.libretro.com/guides/latency/)
