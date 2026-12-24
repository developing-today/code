---
slug: raylib-60-c99-arcade-host-wasm-roc
title: "raylib 6.0 (April 2026): Zero-Dependency C99 Arcade Host for Roc, Rust, Zig, Wasm, and Android"
category: software-tools
lane: games-and-engines
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - roc.md
  - defold-114-wasm-slug-vector-fonts-webgpu.md
  - godot-46-to-48-libgodot-jolt-web-export.md
  - mml-webaudio-chiptune.md
  - ../topics-concepts/deterministic-rollback-netcode-wasm-arcade.md
---

# raylib 6.0 (April 2026): Zero-Dependency C99 Arcade Host for Roc, Rust, Zig, Wasm, and Android

## Summary

Released **April 23, 2026**, **raylib 6.0** marks 12+ years of minimalist C99 game-library engineering (+2,000 commits since `5.5`, 600 total API functions, +215 unified examples managed by the new `rexm` cross-platform build/test harness, and +850 contributors). With **zero external dependencies**, a standalone OpenGL abstraction (`rlgl`), a CPU software renderer (`rlsw`), and **+70 language bindings**, raylib 6.0 is a uniquely clean C-ABI host target for **Roc** arcade platforms (`#28437`), Zig/Rust prototypes, Emscripten HTML5/Wasm builds, Raspberry Pi, and Android.

## Architecture & Evolution

- **Zero-Dependency C99 Core**: All required decoders and platform glue are vendored directly into the C99 codebase—no CMake dependency web, no heavy editor runtime, and a flat procedural C ABI (`InitWindow`, `BeginDrawing`, `DrawTexture`, `CloseWindow`) that maps 1:1 to FFI boundaries in Roc, Rust, Zig, or Deno.
- **Modular Subsystems**:
  - **`rlgl`**: Standalone OpenGL 1.1 / 2.1 / 3.3 / 4.3 / ES 2.0 / ES 3.0 immediate-mode-style batching layer.
  - **`rlsw`**: Pure software rendering backend requiring no GPU/OpenGL driver—valuable for headless CI visual golden tests and constrained environments.
  - **`raymath` & Audio**: Header-only vector/matrix/quaternion math plus built-in audio loading/streaming for WAV, QOA, OGG, MP3, FLAC, XM, and MOD tracker formats (complementing [MML & WebAudio Chiptune](mml-webaudio-chiptune.md)).
- **raylib 6.0 Milestones (Apr 23, 2026)**: Added +20 API functions (600 total), +70 community examples (+215 total), unified example headers/structure, and introduced **`rexm`** (raylib examples manager) for automated multi-platform building and testing across desktop, Android, and HTML5.

## Design Trade-Offs & Failure Modes

- **Intentional Spartan Limits**: As explicitly documented by raysan5, raylib enforces simplicity by design:
  - Single window with a single OpenGL context by default (no multi-window editor workflows).
  - Resizing or moving the window pauses the main render loop on desktop platforms that block during modal window drags.
  - `RenderTexture` targets are vertically flipped (matching OpenGL framebuffer coordinates), requiring explicit flip handling on draw.
  - Built-in text rendering lacks FreeType2/HarfBuzz/Slug fidelity—**no RTL scripts, ligatures, or color emoji** out of the box (compare Defold `1.14`'s [Slug GPU vector fonts](../topics-concepts/slug-gpu-vector-font-rendering.md)).
- **No Built-In Scene Graph, ECS, or Accessibility Tree**: Arcade hosts built on raylib must supply their own deterministic fixed-timestep loop, input-replay recorder, and screen-reader/ARIA bridge.

## Cross-Platform, Wasm & Android Implications

- **HTML5 / WebAssembly**: Compiles cleanly via Emscripten (`WebGL` via `rlgl` ES 2.0/3.0), yielding small single-file Wasm payloads ideal for static CDN hosting on Cloudflare Pages.
- **Android & Embedded**: Ships prebuilt/buildable Android NDK and Raspberry Pi targets, making it viable for both handheld arcade cabinets and Android APK shells without a heavy VM runtime.

## Concrete Relevance to `developing-today/code` & ROC Arcade Catalog (`#28437`)

- **Ideal Roc Host Platform**: Because [Roc](roc.md) separates pure application logic from an imperative host platform across a C ABI, raylib 6.0's flat C99 API (`600` functions, zero external deps) is an exceptionally clean candidate for a thin `roc-arcade` native + Emscripten/Wasm host.
- **Headless CI Visual Verification**: Pairing raylib's `rlsw` software renderer with deterministic fixed-step inputs (see [Deterministic Replay Overlays](../topics-concepts/deterministic-replay-overlays.md) and [ID Run v1](../protocols-standards/id-run-v1.md)) enables GPU-free screenshot regression testing in Nix/Linux CI.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: raylib `6.0` release date (Apr 23, 2026), +2,000 commits, 600 API functions, +215 examples, `rexm` tool, `rlgl`/`rlsw` modules, QOA/XM/MOD audio support, and documented single-window/text limitations are from official raylib release notes and GitHub repository docs.
- **Open / Speculative**: Exact Emscripten `.wasm` + `.js` Brotli footprint for a minimal Roc + raylib 6.0 2D arcade cartridge compared directly against Defold `1.14.2`'s `1.06 MB` baseline.

## Primary Citations

- [raylib 6.0 Release Devlog (Apr 23, 2026)](https://raysan5.itch.io/raylib/devlog/1497342/raylib-60-released)
- [raylib Official CHANGELOG (GitHub)](https://github.com/raysan5/raylib/blob/master/CHANGELOG)
- [raylib Repository Features & Limitations](https://github.com/raysan5/raylib.git?ref=5.5)
