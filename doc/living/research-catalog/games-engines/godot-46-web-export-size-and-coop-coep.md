---
slug: godot-46-web-export-size-and-coop-coep
title: "Godot 4.6 Web Exports on Cloudflare Pages: Size Budgets, MIME Headers & COOP/COEP Threading"
category: games-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - godot-45-46-wasm-simd-jolt-web-export-2026.md
---

# Godot `4.6` Web Exports on Cloudflare Pages: Size Budgets, MIME Headers & `COOP`/`COEP` Threading

## Starter Summary

Builds on [Godot `4.5`–`4.6`'s default Wasm SIMD Web exports](godot-45-46-wasm-simd-jolt-web-export-2026.md) to document exact Cloudflare Pages/Workers response headers (`application/wasm`, `Cross-Origin-Opener-Policy`, `Cross-Origin-Embedder-Policy`, Brotli compression) and single-threaded vs. `SharedArrayBuffer` trade-offs.

## Key Questions for `r2` Promotion

1. **Cold-Load Budget**: Measure Brotli-compressed `.wasm` + `.pck` cold-start time on Cloudflare Pages vs. native Rust/Roc Wasm builds.
2. **Discord Activity & Embedded Iframes**: Document `COOP`/`COEP` / `credentialless` constraints when hosting Wasm games inside iframes.

## Primary Citations

- [Godot Docs — Exporting for the Web](https://docs.godotengine.org/en/latest/tutorials/export/exporting_for_web.html)
