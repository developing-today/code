---
title: "SDL3 (3.4.x, SDL_mixer 3, SDL_image 3.4.0) & Raylib 6.0–6.2 (ROS Audit) 2D Arcade Host Late-2026 Refresh"
lane: "games-and-engines"
batch: "lane1-b064"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "sdl3"
  - "sdl-gpu"
  - "sdl-mixer"
  - "raylib"
  - "security-audit"
  - "2d-arcade"
  - "refresh"
---

# SDL3 (`3.4.x`, `SDL_mixer 3`, `SDL_image 3.4.0`) & Raylib `6.0`–`6.2` (ROS Audit) 2D Arcade Host Late-2026 Refresh

## Executive Summary

This refresh updates our earlier [SDL3 3.4 & SDL_GPU](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md), [Raylib 5.5–6.0 Software Renderer](./raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md), and [Raylib 6.2 Oct 2026 Parity](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md) notes with late-2026 satellite releases, 2D GPU-state APIs, and security hardening:

1. **SDL3 Satellite Suite Complete (Nov–Dec 2026)**: Following `SDL_net 3` (Jun 4, 2026), **`SDL_image 3.4.0`** shipped **Nov 30, 2026** and **`SDL_mixer 3`** reached official release on **Dec 1, 2026** ([SDL Announcements](https://discourse.libsdl.org/c/sdl-announcements/5)). Meanwhile, core **SDL3 `3.4.x`** adds built-in PNG/JPEG loading (`SDL_LoadPNG`, `SDL_LoadJPG`, `SDL_LoadTexture`), `SDL_SCALEMODE_PIXELART`, `SDL_RenderTexture9GridTiled`, Emscripten `SDL_WINDOW_FILL_DOCUMENT`, and **custom GPU render state hooks inside the 2D renderer** (`SDL_SetGPURenderStateSamplerBindings`, `SDL_SetGPURenderStateStorageTextures`, `SDL_SetGPURenderStateStorageBuffers`) ([libsdl-org/SDL Releases](https://github.com/libsdl-org/SDL/releases), [SDL 3.4 Overview](https://foo-z.com/en/blog/others14-sdl-3-4-bilibili-intro/)).
2. **Raylib `6.0` (Apr 2026) -> `6.2` (Oct 2026, ROS Security Audit)**: Raylib `6.0` introduced its software renderer + `PLATFORM_MEMORY` direct framebuffer backend (across SDL, RGFW, DRM, Win32, Emscripten), 40+ filesystem helpers, and redesigned GPU skinning; `6.2` expanded the API to **619 functions** (225 examples), aligned CPU `Image` drawing with GPU `Texture` drawing, and **remediated multiple security findings from a professional audit by Radically Open Security (ROS)** ([raysan5/raylib Releases](https://github.com/raysan5/raylib/releases)).

## Late-2026 Host Comparison: SDL3 `3.4.x` + `SDL_mixer 3` vs. Raylib `6.2`

| Dimension                   | SDL3 `3.4.x` + `SDL_mixer 3` / `SDL_image 3.4.0`                                                                              | Raylib `6.2` (Oct 2026)                                                    |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| 2D + Custom Shaders         | 2D renderer now supports custom GPU samplers, storage textures & storage buffers + `SDL_SCALEMODE_PIXELART`                   | Immediate-mode 2D/3D + full CPU `Image` <-> GPU `Texture` API parity       |
| Headless / Software Testing | `SDL_SetSoftwareRendererWindow` / `Surface`; KMSDRM max-refresh default                                                       | Dedicated **`PLATFORM_MEMORY`** direct framebuffer + CPU software renderer |
| Audio & Media Stack         | Official **`SDL_mixer 3`** (Dec 1, 2026) + built-in BMP/PNG/JPEG (`SDL_LoadTexture`)                                          | Built-in `raudio` + image/font/filesystem APIs (zero external deps)        |
| Security & Stability        | Fixed Vulkan texture-bind crash, Apple `SDL_QueryGPUFence()`, Android float audio crash & Switch 2/8BitDo/Flydigi controllers | **Radically Open Security (ROS) audit** findings addressed in `6.2`        |
| Web / Emscripten Fit        | `SDL_WINDOW_FILL_DOCUMENT`, Canvas ID & keyboard element binding                                                              | Native Emscripten backend + `PLATFORM_MEMORY`                              |

Sources: [libsdl-org/SDL Releases](https://github.com/libsdl-org/SDL/releases), [SDL Announcements](https://discourse.libsdl.org/c/sdl-announcements/5), [SDL 3.4 Overview](https://foo-z.com/en/blog/others14-sdl-3-4-bilibili-intro/), [raysan5/raylib Releases](https://github.com/raysan5/raylib/releases).

## Technical Deep Dive

### 1. SDL3 2D-to-GPU Bridge & Cabinet Hardware Fixes

Prior to `3.4.x`, using custom shaders or storage buffers in SDL3 meant abandoning the 2D `SDL_Renderer` for raw `SDL_GPU`. The new `SDL_SetGPURenderStateSamplerBindings()`, `SDL_SetGPURenderStateStorageTextures()`, and `SDL_SetGPURenderStateStorageBuffers()` APIs—plus `SDL_SCALEMODE_PIXELART` and GPU-to-2D texture property wrapping—let 2D arcade hosts keep SDL's sprite/9-grid batching while injecting CRT or palette-LUT GPU passes ([libsdl-org/SDL Releases](https://github.com/libsdl-org/SDL/releases), [SDL 3.4 Overview](https://foo-z.com/en/blog/others14-sdl-3-4-bilibili-intro/)). Practical cabinet/handheld fixes also landed: KMSDRM now defaults to the highest refresh rate (fixing 0 Hz high-refresh reports), `SDL_HasSVE2()` detects ARM SVE2, and HIDAPI/Bluetooth support covers 8BitDo Ultimate 2C/2.4G, Flydigi Vader 4/5 Pro & Apex 6, and Switch 2 Joy-Con disambiguation.

### 2. Raylib `6.2` ROS Audit & Deterministic Headless Testing

Because arcade hosts parse untrusted cartridge assets (images, fonts, audio, models), Raylib `6.2`'s remediation of findings from **Radically Open Security (ROS)** meaningfully improves its posture for third-party cartridge playback ([raysan5/raylib Releases](https://github.com/raysan5/raylib/releases)). Combined with `PLATFORM_MEMORY` (direct CPU framebuffer output without a display server) and CPU `Image` / GPU `Texture` API parity, Raylib `6.2` remains uniquely convenient for CI golden-frame regression testing ([Raylib 6.0 Headless Golden-Frame Testing](./raylib-60-platform-memory-headless-golden-frame-testing.md)).

## Relevance to ROC Arcade (`#28437`)

- **Primary Native Host (`SDL3 3.4.x` + `SDL_mixer 3`)**: Now that `SDL_mixer 3` (Dec 2026) and `SDL_image 3.4.0` are officially out alongside `SDL_SCALEMODE_PIXELART` and 2D custom GPU render states, SDL3 is a complete batteries-included native/Wasm arcade host; see [SDL3 `3.4` 2D GPU-State + `SDL_mixer 3` vs. Raylib `6.2` Host Matrix for ROC Arcade (Starter)](./sdl3-34-2d-gpu-state-mixer-3-vs-raylib-62-for-roc-arcade-starter.md).
- **CI Golden-Frame Option**: Pair SDL3 `SDL_SetSoftwareRendererSurface` or Raylib `6.2` `PLATFORM_MEMORY` for deterministic headless framebuffer diffs in CI.

## References

- [libsdl-org/SDL Releases — GitHub](https://github.com/libsdl-org/SDL/releases)
- [SDL Official Announcements (`SDL_mixer 3`, `SDL_image 3.4.0`, `SDL_net 3`)](https://discourse.libsdl.org/c/sdl-announcements/5)
- [SDL 3.4 Release Overview & Technical Notes](https://foo-z.com/en/blog/others14-sdl-3-4-bilibili-intro/)
- [raysan5/raylib Releases — GitHub](https://github.com/raysan5/raylib/releases)
