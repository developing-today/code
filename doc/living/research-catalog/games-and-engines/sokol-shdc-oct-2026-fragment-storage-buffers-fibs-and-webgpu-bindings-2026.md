---
title: "Sokol & sokol-shdc (Oct 2026): Fragment Storage Buffers, fibs Build System & Multi-Language WebGPU Bindings"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "sokol"
  - "sokol-shdc"
  - "webgpu"
  - "fibs"
  - "zig"
  - "rust"
---

# Sokol & sokol-shdc (Oct 2026): Fragment Storage Buffers, fibs Build System & Multi-Language WebGPU Bindings

## Executive Summary

Across 2026, Andre Weissflog's **`floooh/sokol`** C99 header ecosystem (actively updated through **December 22, 2026**) and its cross-compiler **`sokol-shdc`** (`floooh/sokol-tools`) shipped a major set of shader, resource-limit, and tooling upgrades ([floooh/sokol](https://github.com/floooh/sokol), [sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md)). The headline October 2026 milestone (**Oct 11, 2026**) unlocks **writing to storage buffers from fragment shaders**—fixing HLSL UAV register allocation so UAV bind slots no longer collide with D3D11 render-target slots—while **Oct 9, 2026** adds an explicit compile error when exceeding the **32 combined texture-sampler** ceiling ([sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md)).

Earlier in 2026, `sokol-shdc` migrated its build system from `fips` to **`fibs`** (`fips 2.0`), adjusted resource bind limits (**28 -> 32** resource views, **16 -> 12** samplers), hardened Metal binary flags (`-std=macos-metal1.2` / `-std=ios-metal2.0`), and re-enabled **WebGPU/Tint** optimizer output ([sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md), [floooh/fibs](https://github.com/floooh/fibs), [Andre Weissflog Bluesky](https://bsky.app/profile/flohofwoe.bsky.social/post/3n2tggiylsk2r)). Combined with auto-generated bindings for **Zig, Rust, Odin, Nim, D, Jai, and C3**, Sokol remains the leanest cross-backend native + WebAssembly/WebGPU host foundation for 2D/retro arcade runtimes ([Sokol Vulkan Resource Views & Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md), [TIC-80 1.4.1 WebGPU + Sokol Wasm](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)).

## 2026 `sokol-shdc` & Ecosystem Milestones

| Date (2026)        | Change in `sokol-shdc` / Sokol                                                                                                    | Practical Impact for Cross-Platform Game Hosts                                                                                   |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| **Jan 16, 2026**   | Migrated build system from `fips` to **`fibs`** (`fips 2.0`); resource view slots **28 -> 32**, sampler slots **16 -> 12**        | Cleaner CMake-backed builds and more storage/texture views per shader stage                                                      |
| **Feb 7–23, 2026** | Metal binary output passes `-std=macos-metal1.2` / `-std=ios-metal2.0`; rejects unsupported texture uniform types (`#209`/`#211`) | Enables dual-source blending on Metal and catches invalid shader uniforms at compile time                                        |
| **Apr 25, 2026**   | Re-enabled optimizer output for **WebGPU/Tint** (`#213`/`#214`)                                                                   | Eliminates misleading debug asserts on unused shader resources in WGSL output                                                    |
| **Oct 9, 2026**    | New compile error when combined texture-samplers exceed **32**                                                                    | Prevents silent backend failures on texture-heavy sprite/tilemap shaders                                                         |
| **Oct 11, 2026**   | **Fragment-stage storage buffer writes** enabled; HLSL UAV register allocation separated from D3D11 RTV slots                     | Unlocks fragment-driven tile/visibility/debug buffers and custom CRT post-process passes across D3D11, Metal, Vulkan, and WebGPU |

Sources: [sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md), [floooh/fibs](https://github.com/floooh/fibs), [floooh/sokol](https://github.com/floooh/sokol).

## Technical Deep Dive

### 1. Core Header Scope & First-Class WebAssembly / WebGPU

`floooh/sokol` keeps its footprint minimal via standalone C99 headers:

- **`sokol_gfx.h`**: Abstracts **GL 3.3**, **GLES3/WebGL2**, **D3D11**, **Metal**, and **WebGPU** behind a uniform resource-and-pipeline API.
- **`sokol_app.h`**: Handles windowing and input across **Win32, macOS, Linux X11, iOS, Wasm, Android, and UWP**.
- **`sokol_audio.h`**: Streams low-overhead PCM audio over **WASAPI, CoreAudio, PulseAudio/ALSA, and Emscripten WebAudio** (including `ScriptProcessorNode` fallback).

WebAssembly is treated as a first-class target with minimal binary overhead, making Sokol attractive for browser-playable arcade catalogs ([floooh/sokol](https://github.com/floooh/sokol)).

### 2. Fragment-Stage Storage Buffer Writes & D3D11 UAV Safety

Before October 11, 2026, `sokol-shdc` restricted writable storage buffers away from fragment shaders largely because D3D11 shares UAV and render-target view (`RTV`) slot namespaces. By adjusting HLSL UAV register allocation so UAV bind slots never collide with active D3D11 render target slots, `sokol-shdc` now permits portable fragment-shader storage buffer writes ([sokol-tools CHANGELOG](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md)). For arcade hosts, this enables GPU-side hit-testing, order-independent pixel effects, or per-frame telemetry counters without requiring a separate compute dispatch.

### 3. Auto-Generated Multi-Language Bindings & Proven 2D/Arcade Adoption

Sokol automatically updates language bindings directly from its C headers for **`sokol-zig`**, **`sokol-odin`**, **`sokol-nim`**, **`sokol-rust`**, **`sokol-d`**, **`sokol-jai`**, and **`sokol-c3`** ([floooh/sokol](https://github.com/floooh/sokol)). Notable 2D and fantasy-console projects running on Sokol include **Soluna** (a 2D Lua framework by `@cloudwu`), **MEG-4** (a C89 fantasy console ported to Sokol), and single-file Pacman implementations in C99 and Zig ([floooh/sokol](https://github.com/floooh/sokol)).

## Relevance to ROC Arcade (`#28437`)

- **Host Architecture**: Complements [Sokol-Zig vs. SDL3 GPU & wgpu for ROC Arcade Host (Starter)](./sokol-zig-vs-sdl3-gpu-and-wgpu-for-roc-arcade-host-starter.md) with concrete 2026 shader-compiler limits (32 resource views, 12 samplers, 32 combined texture-samplers).
- **WebGPU Parity**: Re-enabled WebGPU/Tint optimization (`#213`/`#214`) plus fragment storage buffer writes make `sokol-shdc` a single-source shader pipeline for desktop and browser ROC Arcade shells; see [Sokol-shdc WebGPU & Fragment Storage Buffers for ROC Arcade (Starter)](./sokol-shdc-webgpu-and-fragment-storage-buffers-for-roc-arcade-starter.md).
- **Roc Native / Zig FFI**: `sokol-zig` and `sokol-rust` auto-generated bindings map cleanly onto Roc platform hosts without pulling in heavyweight engine dependencies.

## References

- [floooh/sokol Repository](https://github.com/floooh/sokol)
- [floooh/sokol-tools CHANGELOG.md](https://github.com/floooh/sokol-tools/blob/master/CHANGELOG.md)
- [floooh/fibs Build System](https://github.com/floooh/fibs)
- [Andre Weissflog Bluesky Update on Sokol / sokol-shdc](https://bsky.app/profile/flohofwoe.bsky.social/post/3n2tggiylsk2r)
