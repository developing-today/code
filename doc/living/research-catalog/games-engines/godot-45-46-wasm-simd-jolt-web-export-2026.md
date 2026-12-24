---
slug: godot-45-46-wasm-simd-jolt-web-export-2026
title: "Godot 4.5–4.6 (2025–2026): Default WebAssembly SIMD, Jolt Physics Web Benchmarks & Emscripten Export Trade-Offs"
category: games-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - godot-46-web-export-size-and-coop-coep.md
  - ../crosscutting/latency-ladder.md
---

# Godot `4.5`–`4.6` (2025–2026): Default WebAssembly SIMD, Jolt Physics Web Benchmarks & Emscripten Export Trade-Offs

## Summary

Starting in **Godot `4.5 dev 5`** (June 2025) and continuing through **Godot `4.6` / `4.7`**, Godot enabled **WebAssembly SIMD** by default in its Emscripten Web export templates—delivering **1.37x–2.0x** representative CPU speedups on Jolt Physics stress tests and delaying the fixed-timestep "spiral of death" by **10x–14x** under heavy browser load with zero developer code changes.

## Architecture & Evolution

- **Emscripten WebAssembly SIMD by Default (`4.5 dev 5` -> `4.6`)**:
  - With all major browsers supporting Wasm SIMD for ~2+ years, Godot flipped SIMD on in official Web export builds (`.wasm` engine module + `.pck` asset pack).
  - **Calinou Jolt Physics Stress Benchmarks (Jun 5, 2025; i9-13900K / RTX 4090 / Fedora 42)**:
    - _300 barrels (representative CPU load)_: **2.0x** faster on Firefox 138; **1.37x** faster on Chromium 134.
    - _600 barrels (heavy saturation)_: **10.17x** higher FPS on Firefox 138; **14.17x** higher FPS on Chromium 134 (delaying the fixed-timestep physics "spiral of death").
- **Web Platform Constraints Preserved Across `4.5` -> `4.6`**:
  - Web exports still require serving `.wasm` with strict `application/wasm` MIME types, handling browser user-gesture gates before audio playback, and managing custom build size optimization (`optimizing_for_size.html`) to keep download times acceptable.

## Design Trade-Offs & Failure Modes

- **Not a GPU Silver Bullet**: Godot's maintainers emphasize that Wasm SIMD accelerates CPU-bound physics/math/audio loops (`1.5x–2x` typical) but does **nothing** for GPU draw-call or shader bottlenecks and cannot rescue unoptimized scenes once they cross the spiral-of-death cliff.
- **Engine Weight vs. Minimalist Wasm**: Even with size-optimized Emscripten builds, Godot's `.wasm` + `.pck` payload is orders of magnitude larger than a 64 KB WASM-4 cart or a slim Rust/Roc WebAssembly module.

## Cross-Platform, Wasm & Android Implications

- Validates enabling `-C target-feature=+simd128` by default for **every** CPU-heavy Rust/Roc/C++ WebAssembly game build targeting modern 2026 browsers.

## Concrete Relevance to `developing-today/code`

- **ROC Arcade Web Builds (`#28437`)**: Adopt **Wasm SIMD128** as a baseline compiler flag for browser physics/audio builds, and enforce strict `application/wasm` MIME headers + **[COOP/COEP size/threading audits](godot-46-web-export-size-and-coop-coep.md)** on Cloudflare Pages/Workers.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Godot `4.5 dev 5` (`2025-06-02`) default Wasm SIMD rollout, Calinou Jolt Physics barrel benchmarks (`2025-06-05`: Firefox 138 `2x` / `10.17x`, Chromium 134 `1.37x` / `14.17x`, `1.5x–2x` representative caveat, spiral-of-death explanation, zero GPU effect), `4.5 -> 4.6` upgrade docs, Emscripten `.wasm`/`.pck` architecture, and `application/wasm` MIME requirement are verified from `godotengine.org` and `docs.godotengine.org`.

## Primary Citations

- [Godot Engine — Upcoming (Serious) Web Performance Boost: Wasm SIMD & Jolt Benchmarks (Jun 5, 2025)](https://godotengine.org/article/upcoming-serious-web-performance-boost/)
- [Godot Docs (`4.6` / `latest`) — Exporting for the Web](https://docs.godotengine.org/en/latest/tutorials/export/exporting_for_web.html)
- [Godot Docs (`4.6`) — Optimizing a Build for Size](https://docs.godotengine.org/en/4.6/engine_details/development/compiling/optimizing_for_size.html)
