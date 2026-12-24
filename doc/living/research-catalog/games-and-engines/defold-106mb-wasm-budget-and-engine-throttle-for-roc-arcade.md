---
slug: defold-106mb-wasm-budget-and-engine-throttle-for-roc-arcade
title: "Adopting Defold 1.12's 1.06 MB Wasm Size Budget & Idle Engine Throttling for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md
---

# Adopting `Defold 1.12`'s `1.06 MB` Wasm Size Budget & Idle Engine Throttling for `ROC Arcade`

## Starter Summary

Applies [`Defold 1.12.0`–`1.12.4`'s `1.06 MB` HTML5/Wasm stripping discipline, `WebGPU` backend, and `sys.set_engine_throttle` idle-frame API](defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md) to `ROC Arcade` (#28437) and `Launchpad`.

## Key Questions for `r2` Promotion

1. **CI Size Gate**: Enforce a `< 1.5 MB` brotli-compressed Wasm ceiling on the `ROC Arcade` browser shell by stripping unused networking/compression crates.
2. **Idle-Frame Throttling**: Add input-woken frame throttling for arcade catalog menus and turn-based games to save laptop/Android battery.

## Primary Citations

- [Defold — `Defold 1.12.4` Release Notes](https://defold.com/2026/05/04/Defold-1-12-4/)
