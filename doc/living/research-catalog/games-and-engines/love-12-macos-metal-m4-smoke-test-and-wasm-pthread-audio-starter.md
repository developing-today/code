---
title: "LÖVE 12 macOS Metal M4 Smoke Test & Wasm Pthread Audio (Starter)"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "starter"
  - "love2d"
  - "defold"
  - "metal"
  - "wasm-pthread"
  - "roc-arcade"
---

# LÖVE 12 macOS Metal M4 Smoke Test & Wasm Pthread Audio (Starter)

> **Status**: `r1` starter draft seeded from [LÖVE 12 (Dec 2026 macOS 12 / SDL3 / M4 Metal) & Defold extension-fmod (wasm_pthread-web) Refresh](./love-12-dec-2026-macos-12-sdl3-and-defold-fmod-wasm-pthread-refresh-2026.md).

## Problem Statement
Shipping 2D arcade prototypes and web-playable builds in late 2026 hits two concrete platform sharp edges:
1. **Apple Silicon M4 / macOS Sequoia**: LÖVE 12 raised its macOS floor to **12.0** and carries open reports (`#2172`) of OpenGL window init failure and Metal rendering freezes on window focus ([LÖVE Issue #2172](https://github.com/love2d/love/issues/2172), [love2d/love](https://github.com/love2d/love)).
2. **Browser Audio Threading**: Defold's `extension-fmod` (`2.03.09`) splits browser output into **`js-web`**, **`wasm-web`**, and **`wasm_pthread-web`** with automatic fallback so games work both with and without COOP/COEP cross-origin isolation ([defold/extension-fmod Releases](https://github.com/defold/extension-fmod/releases)).

## Starter Verification Matrix
- **macOS 12+ / M4 Focus Cycle**: Launch, alt-tab away, refocus, resize, and toggle fullscreen while verifying frame counter advancement on Metal.
- **Browser Header Fallback**: Verify clean degradation from `wasm_pthread-web` to `wasm-web` when `SharedArrayBuffer` / COOP+COEP headers are absent.
- **ARM64 Linux Parity**: Smoke-test native audio and SDL3/OpenGL ES or Vulkan initialization on `arm64-linux`.

## Next Steps for `r2` Promotion
- Document a repeatable smoke-test harness for ROC Arcade desktop (macOS Metal, Windows Vulkan/OpenGL, ARM64 Linux) and web targets.
