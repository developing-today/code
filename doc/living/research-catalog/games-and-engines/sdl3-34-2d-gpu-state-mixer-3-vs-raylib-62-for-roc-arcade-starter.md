---
title: "SDL3 3.4 2D GPU-State + SDL_mixer 3 vs. Raylib 6.2 Host Matrix for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b064"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "starter"
  - "sdl3"
  - "sdl-mixer"
  - "raylib"
  - "roc-arcade"
---

# SDL3 `3.4` 2D GPU-State + `SDL_mixer 3` vs. Raylib `6.2` Host Matrix for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [SDL3 (`3.4.x`, `SDL_mixer 3`, `SDL_image 3.4.0`) & Raylib `6.0`–`6.2` (ROS Audit) 2D Arcade Host Late-2026 Refresh](./sdl3-34-mixer-3-image-34-and-raylib-62-ros-audit-late-2026-refresh.md).

## Starter Evaluation Checklist

- Prototype a ROC Arcade 2D host using `SDL3 3.4.x` (`SDL_SCALEMODE_PIXELART`, `SDL_SetGPURenderStateStorageBuffers` for CRT/palette passes, `SDL_WINDOW_FILL_DOCUMENT` on Emscripten) + official `SDL_mixer 3` ([libsdl-org/SDL Releases](https://github.com/libsdl-org/SDL/releases), [SDL Announcements](https://discourse.libsdl.org/c/sdl-announcements/5)).
- Compare headless golden-frame CI speed between `SDL_SetSoftwareRendererSurface` and Raylib `6.2` `PLATFORM_MEMORY` (with ROS security fixes) ([raysan5/raylib Releases](https://github.com/raysan5/raylib/releases)).
