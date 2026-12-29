---
title: "LÖVE 12 macOS Metal M4 Smoke Test & Wasm Pthread Audio"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
  - "#28437"
tags:
  - "r2"
  - "love2d"
  - "defold"
  - "metal"
  - "wasm-pthread"
  - "roc-arcade"
---

# LÖVE 12 macOS Metal M4 Smoke Test & Wasm Pthread Audio

> **Status**: `r2` research article promoted from the `r1` starter draft seeded by [LÖVE 12 (Dec 2026 macOS 12 / SDL3 / M4 Metal) & Defold extension-fmod (wasm_pthread-web) Refresh](./love-12-dec-2026-macos-12-sdl3-and-defold-fmod-wasm-pthread-refresh-2026.md).

## Executive Summary

Shipping 2D arcade prototypes across desktop and browser targets in late 2026 requires explicit smoke-test gates around two sharp platform edges:

1. **Apple Silicon M4 / macOS Sequoia Metal Regressions in LÖVE 12**: LÖVE 12 raises its macOS floor to **12.0**, and upstream issue reports on MacBook Pro M4 / macOS Sequoia 15.7 document OpenGL window initialization failures where Metal is the only renderer that initializes—yet Metal freezes on window focus ([LÖVE Issue #2172](https://github.com/love2d/love/issues/2172)), alongside CMake-built LÖVE 12 Metal startup crashes ([LÖVE Issue #2354](https://github.com/love2d/love/issues/2354)).
2. **Browser Audio Threading & Multi-Target Packaging in Defold `extension-fmod`**: Between `v0.1.0-alpha` (`2025-10-25`) and `v0.1.1` (`2026-09-05`), `defold/extension-fmod` upgraded FMOD Studio/Core to `2.03.09`, removed the intermediate `libfmodbridge` layer, split HTML5 output into **`js-web`**, **`wasm-web`**, and **`wasm_pthread-web`** with automatic fallback, added **`arm64-linux`**, added **Android R8 keep rules**, and fixed `wasm_pthread-web` Emscripten link flags rejected by Defold Extender (`#67`) ([`defold/extension-fmod` Releases](https://github.com/defold/extension-fmod/releases), [`defold/extension-fmod`](https://github.com/defold/extension-fmod)).

## Evidence Classification

### Verified Facts (Primary Sources)

- **LÖVE 12 macOS Floor & M4 Metal Issues**: LÖVE 12 targets macOS 12.0+. On MacBook Pro M4 running macOS Sequoia 15.7, issue `#2172` documents OpenGL window initialization failing so Metal is the only initializing renderer, followed by Metal freezing when the window receives focus ([LÖVE Issue #2172](https://github.com/love2d/love/issues/2172), [`love2d/love`](https://github.com/love2d/love)). Separately, issue `#2354` (August 2026) tracks Metal startup crashes in CMake-built LÖVE 12 binaries ([LÖVE Issue #2354](https://github.com/love2d/love/issues/2354)).
- **Defold `extension-fmod` Release Timeline**:
  - **`v0.1.0-alpha` (`2025-10-25`)**: Updated FMOD Studio & Core API to `2.03.09`, resolved Emscripten `cwrap` / `_emscripten_asm_const_int` link/runtime errors, and added `wasm_pthread-web` HTML5 support with automatic fallback ([`defold/extension-fmod` Releases](https://github.com/defold/extension-fmod/releases)).
  - **`v0.1.0-alpha.2` (`2026-01-26`)**: Removed the intermediate `libfmodbridge` bridge, split HTML5 libraries cleanly into `js-web`, `wasm-web`, and `wasm_pthread-web` directories, and dropped 32-bit `armv7-ios` ([`defold/extension-fmod` Releases](https://github.com/defold/extension-fmod/releases)).
  - **`v0.1.0` (`2026-03-23`)**: Added **`arm64-linux`** support, fixed a Windows bundled crash (`#29`), and migrated build/test automation to `cicd/build.py` ([`defold/extension-fmod` Releases](https://github.com/defold/extension-fmod/releases)).
  - **`v0.1.1` (`2026-09-05`)**: Added Android **R8 keep rules** to prevent shrinking/obfuscation from stripping bundled FMOD Java classes invoked by native Android code ([`defold/extension-fmod` Releases](https://github.com/defold/extension-fmod/releases)).
  - **Extender Link-Flag Fix (`#67`)**: Updated `wasm_pthread-web` Emscripten link flags that Defold Extender previously rejected during cloud/native HTML5 builds ([`defold/extension-fmod`](https://github.com/defold/extension-fmod)).

### Vendor & Upstream Claims

- `defold/extension-fmod` states that its `wasm_pthread-web` build falls back automatically to single-threaded WebAssembly (`wasm-web`) when browser cross-origin isolation (`SharedArrayBuffer` / COOP + COEP) is unavailable ([`defold/extension-fmod` Releases](https://github.com/defold/extension-fmod/releases)).

### Speculation & Unverified Local Assumptions

- Whether upstream LÖVE 12 commits after August 2026 fully resolve both `#2172` (focus freeze) and `#2354` (CMake Metal startup crash) across Xcode-built vs. CMake-built macOS M4 binaries has **not** yet been verified on local M4 hardware.
- Audio latency jitter and buffer underrun differences between `wasm_pthread-web` (COOP/COEP enabled) and `wasm-web` (fallback) under embedded iframe hosting in `Launchpad` remain unmeasured locally.

## Repeatable ROC Arcade Smoke-Test Harness

To prevent silent regressions across desktop, mobile, and browser builds in the 298-game ROC Arcade Catalog, every release candidate should pass the following target matrix:

| Target Platform                            | Renderer / Audio Stack                                                 | Automated / Manual Smoke Checks                                                                                             | Pass Criteria                                                                                              |
| ------------------------------------------ | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **macOS 12+ (Apple Silicon M4 / Sequoia)** | LÖVE 12 Metal (both Xcode and CMake builds)                            | Cold launch; alt-tab away and refocus 5x; window resize; fullscreen toggle; verify monotonic frame counter + audio playback | Zero startup crash (`#2354`), zero focus freeze (`#2172`), frame delta stays `< 50 ms` across focus cycles |
| **Web (Cross-Origin Isolated)**            | HTML5 `wasm_pthread-web` (`COOP: same-origin` + `COEP: require-corp`)  | Load in Chromium/Firefox/Safari; confirm `self.crossOriginIsolated === true`; play FMOD/WebAudio loop for 60s               | Pthread audio worker active; zero `cwrap` / Extender link errors (`#67`); no underrun clicks               |
| **Web (Non-Isolated / Embedded)**          | HTML5 `wasm-web` fallback (COOP/COEP stripped)                         | Load in standard iframe without COOP/COEP headers; confirm `self.crossOriginIsolated === false`; trigger SFX + BGM          | Clean automatic degradation to `wasm-web`; zero uncaught `SharedArrayBuffer` ReferenceError                |
| **ARM64 Linux (`arm64-linux`)**            | SDL3 / OpenGL ES or Vulkan + native audio (`extension-fmod` `v0.1.0+`) | Headless/Wayland/X11 launch; 300-frame soak; audio device init + clean exit code `0`                                        | Parity with `x86_64-linux`; no missing shared-library symbols                                              |
| **Windows (`x86_64`)**                     | Vulkan / OpenGL + bundled FMOD (`v0.1.0+`)                             | Launch packaged bundle (not just dev tree) to guard against `#29` bundled crash                                             | Clean startup, audio playback, and shutdown                                                                |
| **Android (Release / R8 Minified)**        | OpenGL ES / Vulkan + FMOD (`v0.1.1+`)                                  | Build release AAB/APK with R8 shrinking enabled; launch and play audio bank                                                 | Zero `ClassNotFoundException` / JNI lookup failures (R8 keep rules intact)                                 |

## Concrete Relevance to `developing-today/code`

- **Roc (ROC Arcade Catalog)**: Establishes the baseline multi-platform verification gate for Roc-driven 2D arcade games targeting native desktop (`macOS M4`, `arm64-linux`, Windows) and browser play, ensuring audio threading degrades gracefully when games are embedded outside COOP/COEP-isolated pages.
- **Launchpad**: Hosting browser-playable ROC Arcade builds on `Launchpad` requires explicit HTTP header profiles—serving `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` on dedicated play routes for `wasm_pthread-web` audio while keeping `wasm-web` fallback tested for embedded preview cards.
- **`id`**: Any `id` desktop or companion UI surfaces using SDL3/Metal on Apple Silicon M4 should include the same focus-cycle and CMake-vs-Xcode build smoke check to catch Metal swapchain stalls early.
- **Super**: Super's release-readiness checklists for arcade catalog games can encode the six-row smoke matrix above as structured verification gates before promoting a game build from prototype to public catalog release.
- **Fleet**: `Fleet` Linux `arm64-linux` CI runners can execute the `arm64-linux` and headless browser (`COOP/COEP` on vs. off) smoke checks automatically, while tagging macOS M4 Metal focus-cycle checks for physical Apple Silicon runner nodes.

## Primary Sources

- [`love2d/love` Repository](https://github.com/love2d/love)
- [LÖVE Issue #2172 (M4 / macOS Sequoia OpenGL init & Metal focus freeze)](https://github.com/love2d/love/issues/2172)
- [LÖVE Issue #2354 (CMake-built LÖVE 12 Metal startup crash)](https://github.com/love2d/love/issues/2354)
- [`defold/extension-fmod` Repository (`#67` Extender link-flag fix)](https://github.com/defold/extension-fmod)
- [`defold/extension-fmod` Releases (`v0.1.0-alpha` through `v0.1.1`)](https://github.com/defold/extension-fmod/releases)
