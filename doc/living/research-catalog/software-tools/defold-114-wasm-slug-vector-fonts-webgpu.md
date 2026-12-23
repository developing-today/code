---
slug: defold-114-wasm-slug-vector-fonts-webgpu
title: "Defold 1.12–1.14.2: Sub-2MB Wasm Arcade Builds, Slug Vector Fonts, and WebGPU"
category: software-tools
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - godot-46-to-48-libgodot-jolt-web-export.md
  - raylib-60-c99-arcade-host-wasm-roc.md
  - ../topics-concepts/slug-gpu-vector-font-rendering.md
  - ../crosscutting/ux-mobile-accessibility.md
  - ../crosscutting/latency-ladder.md
---

# Defold 1.12–1.14.2: Sub-2MB Wasm Arcade Builds, Slug Vector Fonts, and WebGPU

## Summary

Across releases **1.12.4** (May 4, 2026) through **1.14.2** (December 10, 2026), **Defold** doubled down on what makes it uniquely strong for instant-play web and mobile arcade catalogs: an empty HTML5/WebAssembly runtime shrunk to **1.06 MB**, **LZ4 1.11.0** archive compression, direct WebAssembly monotonic timers, **Slug** GPU runtime vector fonts with COLRv1 emoji support, **WebGPU** pipeline/uniform-buffer stabilization, **Android Perfetto** system trace coordination, and safe-area cutout APIs (`window.get_reserved_areas()`).

## Architecture & Evolution

- **C++/LuaJIT Core with Minimal Wasm Shell**: Defold compiles a lean C++ runtime with Lua/LuaJIT gameplay scripting and native C/C++/Rust extensions (via `dmSDK`), keeping cold-boot bundle sizes an order of magnitude smaller than general-purpose 3D engines.
- **HTML5 / WebAssembly Hardening (`1.12.4`–`1.14.2`)**:
  - **1.06 MB Empty HTML5 Build (`1.12.4`)**: Unused-code stripping trimmed the empty HTML5 output to `1.06 MB`, while `1.14.2` upgraded both the engine and Bob's archive compressor to **LZ4 1.11.0**.
  - **Cache Integrity & Timing (`1.14.2`)**: Persisted HTML5 archive files now redownload automatically when a content hash is missing (preventing stale same-sized cache files from corrupting post-rebuild decompression), and HTML5 builds read the WebAssembly timer directly via Defold's shared monotonic clock.
  - **Shader Link Latency & HiDPI**: `1.14.2` reduced WebGL link stalls for built-in font shaders on Windows browsers; `1.14.1` added HTML5 min/max pixel-ratio limits (`#8040`) so games can cap fill-rate on ultra-dense mobile screens without shrinking the CSS canvas.
- **Slug Vector Fonts & COLRv1 Color Emoji (`1.14.1`)**: Defold integrated the **[Slug](../topics-concepts/slug-gpu-vector-font-rendering.md)** GPU vector-curve font renderer alongside dynamic runtime glyph generation and COLRv1 emoji (`NotoColorEmoji-Regular.ttf`), cutting atlas texture memory while keeping text crisp at arbitrary zoom levels.
- **Graphics & Mobile Platform Upgrades**:
  - OpenGL ES 2.0 and WebGL 1.0 shaders became opt-in (`Exclude GLES 2.0`) to unblock modern shader features (`RGBA16F`/`R32UI`).
  - Texture units per draw doubled from 8 to 16 (`1.12.4`), texture processing gained runtime-selected SIMD backends (`1.14.1`), and WebGPU gained uniform-buffer and pipeline-descriptor lifetime fixes (`1.12.4`/`1.14.2`).
  - Mobile ergonomics added `window.get_reserved_areas()` (Android 9+ and iOS camera cutouts/Dynamic Island) and **Android Perfetto** system trace coordination (`1.14.2`).

## Design Trade-Offs & Failure Modes

- **No Automatic SDF Fallback for Slug Vector Fonts**: Slug vector rendering requires `RGBA16F` and `R32UI` texture formats (unavailable on WebGL 1 / GLES 2) and does **not** automatically fall back to SDF fonts on unsupported GPUs. Arcade titles targeting low-end legacy GPUs must keep SDF/bitmap font fallbacks or gate vector fonts explicitly.
- **Legacy LiveUpdate Signature Removal (`1.12.4`)**: Deprecated LiveUpdate APIs removed `bob.jar` manifest signing keys (`public.der`), validating only engine version compatibility. Teams needing cryptographically verified remote asset packs must verify hashes/signatures at the CDN/application layer (see [Signed Validators & Offline Audit](../topics-concepts/signed-validators-offline-audit.md)).
- **License Nuance**: Defold uses a source-available license (Defold License, free for commercial use, no royalties) rather than MIT/Apache-2.0; teams requiring strict OSI licensing should compare [Godot 4.6–4.8](godot-46-to-48-libgodot-jolt-web-export.md) or [raylib 6.0](raylib-60-c99-arcade-host-wasm-roc.md).

## Benchmarks & Performance Signals

- **Official Release Notes (`1.12.4` / `1.14.1`)**:
  - Empty HTML5 bundle: **1.06 MB** (`1.12.4`).
  - 100k-object transform + animation benchmark (`1.14.1`): **1.17x–3.25x** faster than `1.14.0`; 100k-bunny Metal scene improved from **1.743 ms** to **1.495 ms/frame** (1.17x); hierarchy benchmarks improved **2.59x–2.72x**.
  - Large-project editor load time (`1.12.4`): **6%** faster (`1m31s -> 1m25s`) by skipping `.lua` property scans.

## Cross-Platform, Wasm & Android Implications

- Defold is one of the strongest production references for **sub-2MB instant-play HTML5/Wasm** and **Android/iOS parity** (Perfetto traces, `window.get_reserved_areas()`, HiDPI pixel-ratio caps), directly informing mobile arcade UX budgets (see [Mobile & Accessibility UX](../crosscutting/ux-mobile-accessibility.md)).

## Concrete Relevance to `developing-today/code` & ROC Arcade Catalog (`#28437`)

- **ROC Arcade Catalog Budget Benchmark**: Defold's `1.06 MB` empty HTML5 build, LZ4 archive streaming, content-hashed cache invalidation, and HTML5 pixel-ratio caps set a concrete engineering bar for any ROC/Wasm arcade shell shipped on Cloudflare Pages/Workers.
- **Cutout-Safe Arcade HUDs**: Adopting a `get_reserved_areas()`-style safe-rect contract in our arcade host prevents HUD clipping on notched Android/iOS phones.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `1.12.4` (May 4, 2026), `1.14.1` Beta (Oct 27, 2026), and `1.14.2` (Dec 10, 2026) features, Slug `RGBA16F`/`R32UI` requirements, LZ4 1.11.0, Perfetto integration, and `window.get_reserved_areas()` are documented in official Defold release notes.
- **Vendor Claims**: `1.06 MB` empty HTML5 size and 100k-object `1.17x–3.25x` benchmark speedups are Defold Foundation measurements.
- **Open / Speculative**: Head-to-head real-world WebGPU vs. WebGL 2 frame-time stability on mid-range Android Chrome for Defold `1.14.2`.

## Primary Citations

- [Defold 1.12.4 Release Notes](https://defold.com/2026/05/04/Defold-1-12-4/)
- [Defold 1.14.1 Beta Release Notes](https://forum.defold.com/t/defold-1-14-1-beta/83389)
- [Defold 1.14.2 Beta Release Notes](https://forum.defold.com/t/defold-1-14-2-beta/83585)
- [Defold 1.14.2 Released](https://forum.defold.com/t/defold-1-14-2-has-been-released/83657)
