---
slug: love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026
title: "LÖVE 12.0 Development Milestone (2025–2026): Vulkan/Metal Backends, Compute Shaders, Commercial Steam Nightlies & Remaining Mobile/HiDPI Gaps"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade.md
  - wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md
---

# `LÖVE 12.0` Development Milestone (2025–2026): `Vulkan`/`Metal` Backends, Compute Shaders, Commercial Steam Nightlies & Remaining Mobile/HiDPI Gaps

## Summary

**`LÖVE` (`love2d`)** has spent 2025–2026 polishing its landmark **`12.0` milestone** (`90%` complete as of December 2026), replacing its legacy OpenGL-only renderer with **Vulkan 1.0+ and Metal** alongside **OpenGL 3.3+ / OpenGL ES 3.0+** and **compute shaders**. Although maintainers note that commercial Steam games already ship on `12.0` GitHub Actions nightlies, open milestone issues through December 2026 highlight the long tail of cross-platform windowing, HiDPI scaling, RTL text, and Android/iOS regressions.

## Architecture & Key Capabilities

- **Modernized Graphics & Platform Baseline (`12.0`)**:
  - Raised minimum graphics to **OpenGL 3.3+, OpenGL ES 3.0+, Vulkan 1.0+, or Metal**, unlocking modern shader and compute-shader pipelines while preserving `LÖVE`'s famously concise Lua/LuaJIT API.
  - Raised minimum OS floors to **macOS 10.15**, **iOS 13.0**, and **Windows 7 SP1 (64-bit)**, with Box2D targeting `2.4.2` (`#2198`).
- **Nightly Production Adoption**:
  - Maintainer `slime` confirmed in April 2025 that teams have already shipped commercial Steam titles on `12.0` desktop nightlies via GitHub Actions, leaving mostly polish, documentation, and edge-case bug fixes before the tagged release.

## Design Trade-Offs & Failure Modes

- **Long Release Tail & Mobile/HiDPI Edge Cases**: As of December 2026, remaining open `12.0` milestone issues include Windows system-zoom scaling (`#2155`), `love.window.setMode()` DPI multiplication (`#2264`), Android `t.window.resizable = false` (`#2060`), RTL text rendering (`#1942`), `DistanceJoint` rigidity (`#2380`), and an iOS `27.3` crash (`#2389`)—showing why thin 2D frameworks still struggle with OS-level DPI and mobile lifecycle churn.
- **No First-Class Official Wasm Target**: Unlike `Defold 1.12` (`1.06 MB` HTML5) or `wgpu` (native WebGPU/WebGL2), `LÖVE` web exports rely on community Emscripten/Wasm ports (`love.js`) rather than an upstream-maintained browser backend.

## Concrete Relevance to `developing-today/code`

- **2D Arcade Ergonomics Benchmark**: Compare **[`LÖVE 12.0`'s minimal Lua API vs. `Defold 1.12` and a Rust `wgpu` host for `ROC Arcade` (#28437)](love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `LÖVE 12.0` milestone at `90%` complete (Dec 2026), minimum OS/graphics floors (`macOS 10.15`, `iOS 13.0`, `Windows 7 SP1 64-bit`, `OpenGL 3.3+`/`GLES 3.0+`/`Vulkan 1.0+`/`Metal`), commercial Steam usage of GitHub Actions nightlies, and open milestone bugs (`#1021`, `#1942`, `#2060`, `#2155`, `#2198`, `#2264`, `#2380`, `#2389`) are verified directly from `github.com/love2d/love/milestone/1` and `love2d.org/forums/`.

## Primary Citations

- [GitHub — `love2d/love` `12.0` Milestone (`90%` Complete, Updated Dec 2026)](https://github.com/love2d/love/milestone/1)
- [LÖVE Forums — `12.0` Release Timeline & Minimum Platform/Graphics Specs (Apr–Aug 2025)](https://love2d.org/forums/viewtopic.php?t=96418)
- [LÖVE Forums — `12.0` Status Inquiry (Dec 2, 2026)](https://love2d.org/forums/viewtopic.php?t=96949)
