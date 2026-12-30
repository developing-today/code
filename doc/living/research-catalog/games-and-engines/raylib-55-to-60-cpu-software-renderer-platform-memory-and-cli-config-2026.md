---
slug: raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026
title: "raylib 5.5–6.0 (Apr 2026): Built-In CPU Software Renderer, PLATFORM_MEMORY Headless Framebuffer & CLI Module Stripping"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - raylib-60-platform-memory-headless-golden-frame-testing.md
---

# `raylib 5.5`–`6.0` (Apr 2026): Built-In CPU Software Renderer, `PLATFORM_MEMORY` Headless Framebuffer & CLI Module Stripping

## Summary

Building on **`raylib 5.5`** (Nov 2024: OpenGL ES 3.0, 16-bit HDR textures, SVG loading, GPU-free BDF font loading, gamepad vibration), **`raylib 6.0`** (April 2026) adds a **built-in CPU software renderer** across `SDL`, `RGFW`, `DRM`, `Win32`, and `Emscripten` alongside a brand-new **`PLATFORM_MEMORY`** backend that renders directly into an in-memory framebuffer—unlocking zero-GPU headless golden-frame testing and ultra-clean CLI module stripping (`-DSUPPORT_*=0`).

## Architecture & Evolution

- **Software Renderer & `PLATFORM_MEMORY` (`6.0`, Apr 2026)**:
  - Enables pure-CPU rendering without requiring OpenGL/Vulkan drivers, backed by `SDL`, `RGFW`, `DRM`, `Win32`, `Emscripten`, and `PLATFORM_MEMORY` (direct RAM framebuffer).
  - Aligns the CPU `Image` drawing API 1-to-1 (identical parameter order) with the GPU `Texture` drawing API.
- **Redesigned `config.h` & Animation Stack (`6.0`)**:
  - Replaced rigid header-only toggles with CLI-friendly defines (e.g., `-DSUPPORT_FILEFORMAT_OBJ=0`) to strip unused modules (`rmodels`, `raudio`) cleanly in Nix/CMake/Zig builds.
  - Simplified `Model`, `ModelSkeleton`, and `ModelAnimation` with optimized GPU-skinning.
- **`raylib 5.5` Foundation**:
  - 600+ C API functions with zero external dependencies, 16-bit HDR images/textures, SVG loading, clipboard images, gamepad vibration, and CPU-only BDF font loading.

## Design Trade-Offs & Failure Modes

- **C-API Simplicity vs. Engine Structure**: `raylib` intentionally provides no ECS, scene graph, or editor—keeping binaries tiny and FFI bindings trivial (Rust, Zig, Roc) at the cost of building your own game loop architecture.
- **Software Renderer Throughput**: `PLATFORM_MEMORY` is ideal for 2D pixel/arcade games and headless CI verification, not heavy 3D shaders.

## Cross-Platform, Wasm & Android Implications

- Pure C99 with zero external dependencies compiles cleanly to Linux, Windows, macOS, Android, Raspberry Pi DRM, and Emscripten Wasm—making `raylib 6.0` `PLATFORM_MEMORY` an effortless deterministic renderer for `#28437` ROC Arcade CI!

## Concrete Relevance to `developing-today/code`

- **`#28437` ROC Arcade CI**: Evaluate **[using `raylib 6.0` `PLATFORM_MEMORY` software framebuffer for headless golden-frame arcade CI](raylib-60-platform-memory-headless-golden-frame-testing.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `raylib 5.5` (Nov 18, 2024: OpenGL ES 3.0, 16-bit HDR, SVG, gamepad vibration, GPU-free BDF fonts) and `raylib 6.0` (Apr 2026: CPU software renderer across `SDL`/`RGFW`/`DRM`/`Win32`/`Emscripten`, `PLATFORM_MEMORY` direct framebuffer, aligned `Image`/`Texture` APIs, CLI `-DSUPPORT_*=0` `config.h`, `ModelSkeleton`/`ModelAnimation` GPU skinning) are verified from `github.com/raysan5/raylib/releases` and Wikipedia.

## Primary Citations

- [GitHub — `raysan5/raylib` Releases (`5.5` & `6.0` Software Renderer / `PLATFORM_MEMORY` / `config.h`)](https://github.com/raysan5/raylib/releases)
- [Wikipedia — `Raylib` (`6.0` Released April 2026)](https://en.wikipedia.org/wiki/Raylib)
- [itch.io — `raylib 5.5` Official Devlog (Nov 18, 2024)](https://raysan5.itch.io/raylib/devlog/835825/raylib-55-released)
