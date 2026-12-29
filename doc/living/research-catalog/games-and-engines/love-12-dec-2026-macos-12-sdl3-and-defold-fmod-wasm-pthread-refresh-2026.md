---
title: "LÖVE 12 (Dec 2026 macOS 12 / SDL3 / M4 Metal) & Defold extension-fmod (wasm_pthread-web) Refresh"
lane: "games-and-engines"
batch: "lane1-b063"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "love2d"
  - "sdl3"
  - "metal"
  - "defold"
  - "fmod"
  - "wasm-pthread"
  - "refresh"
---

# LÖVE 12 (Dec 2026 macOS 12 / SDL3 / M4 Metal) & Defold extension-fmod (wasm_pthread-web) Refresh

## Executive Summary

This refresh updates our prior [LÖVE 12.0 Milestone](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md), [LÖVE 12 SDL3 & CMake Packaging](./love-12-sdl3-3410-migration-megasource-cmake-and-linux-packaging-2026.md), and [Defold 1.13–1.14 & LÖVE 12 Late-2026 Refresh](./defold-113-to-114-and-love-12-late-2026-refresh.md) entries with late-2026 runtime, platform-floor, and web-audio shifts:

1. **LÖVE 12 (active Dec 2026)** raised its minimum **macOS deployment target from 10.15 to 12.0**, standardized on out-of-tree CMake builds (`cmake -B build -S .`) over **SDL3** + OpenGL 3.3+/GLES 3.0+/Vulkan 1.0+/Metal (with **no DirectX backend**), and carries an active **Apple Silicon M4 / macOS Sequoia 15.7.3** regression report (`#2172`) where OpenGL fails to initialize and Metal can freeze rendering upon window focus ([love2d/love](https://github.com/love2d/love), [LÖVE Issue #2172](https://github.com/love2d/love/issues/2172), [LÖVE Forum #96869](https://love2d.org/forums/viewtopic.php?t=96869)).
2. **Defold `1.12.1+` & `defold/extension-fmod` (Sep 2026)** removed the intermediate `libfmodbridge` layer to link **FMOD Studio/Core API `2.03.09`** directly in Defold's native extension pipeline (`cicd/build.py`), added **`arm64-linux`**, dropped 32-bit `armv7-ios`, fixed Windows DLL `lib`-prefix placement, and split browser builds into **`js-web`**, **`wasm-web`**, and **`wasm_pthread-web`** with automatic fallback ([Defold 1.12.1 Beta Thread](https://forum.defold.com/t/defold-1-12-1-beta/82252), [defold/extension-fmod Releases](https://github.com/defold/extension-fmod/releases)).

## Delta Summary vs. Earlier 2026 Snapshots

| Engine / Subsystem             | Earlier 2026 State                             | Late-2026 Verified State (Sep–Dec 2026)                                                                                                                                                | Engineering Takeaway                                                                      |
| ------------------------------ | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| **LÖVE 12 macOS Floor**        | macOS 10.15 baseline                           | Minimum macOS bumped **10.15 -> 12.0** (Dec 2026)                                                                                                                                      | Drop pre-Monterey CI runners; align SDL3 + Metal SDK floor                                |
| **LÖVE 12 Graphics Backends**  | SDL3 + OpenGL / Vulkan / Metal                 | Explicitly **no DirectX backend** (Windows uses OpenGL or Vulkan); M4 Sequoia 15.7.3 issue `#2172` (GL window init failure; Metal focus-freeze)                                        | Add explicit Apple Silicon M4 window-focus smoke tests before shipping LÖVE 12 nightlies  |
| **LÖVE 12 Build & Policy**     | Megasource CMake migration                     | Requires out-of-tree CMake (`cmake -B build -S .`); **strict policy rejecting LLM/AI-generated PRs and bug reports**                                                                   | Keep upstream LÖVE bug reports and patches 100% human-authored                            |
| **Defold `extension-fmod`**    | Wrapper via `libfmodbridge`                    | Removed `libfmodbridge`; direct link to **FMOD `2.03.09`** via `cicd/build.py`                                                                                                         | Simpler native extension builds and cleaner symbol resolution                             |
| **Defold Web & Linux Targets** | Single Wasm web audio path; x86_64 Linux focus | Split **`js-web`**, **`wasm-web`**, **`wasm_pthread-web`** (with auto-fallback + Emscripten `cwrap` / `_emscripten_asm_const_int` fixes); added **`arm64-linux`**, dropped `armv7-ios` | Enables multi-threaded web audio where COOP/COEP headers exist while degrading gracefully |

Sources: [love2d/love](https://github.com/love2d/love), [LÖVE Issue #2172](https://github.com/love2d/love/issues/2172), [LÖVE Forum #96869](https://love2d.org/forums/viewtopic.php?t=96869), [Defold 1.12.1 Beta](https://forum.defold.com/t/defold-1-12-1-beta/82252), [defold/extension-fmod Releases](https://github.com/defold/extension-fmod/releases).

## Technical Deep Dive

### 1. LÖVE 12 Runtime Stack, M4 Focus Freeze & AI Policy

LÖVE 12 links **SDL3**, **OpenGL 3.3+ / OpenGL ES 3.0+ / Vulkan 1.0+ / Metal**, **OpenAL**, **Lua/LuaJIT/LLVM-lua**, **FreeType**, **HarfBuzz**, **ModPlug**, **Vorbisfile**, and **Theora** ([love2d/love](https://github.com/love2d/love)). Two operational details matter for teams targeting LÖVE 12 right now:

- **Apple Silicon M4 Risk (`#2172`)**: Reports on MacBook Pro M4 running macOS Sequoia 15.7.3 show OpenGL failing at startup (`Unable to create OpenGL window`) while the Metal backend initializes successfully but can freeze frame presentation when the window gains focus even as background game logic continues ticking ([LÖVE Issue #2172](https://github.com/love2d/love/issues/2172)).
- **Contribution Governance**: `love2d/love` explicitly states that pull requests, bug reports, and contributions created with LLM/generative AI technology are rejected ([love2d/love](https://github.com/love2d/love)).

### 2. Defold `extension-fmod` Direct Linking & `wasm_pthread-web`

In September 2026, `defold/extension-fmod` removed the legacy `libfmodbridge` shim and now links **FMOD Studio/Core API `2.03.09`** directly through Defold's native extension pipeline (`cicd/build.py`), fixing Windows DLL `lib`-prefix placement along the way ([defold/extension-fmod Releases](https://github.com/defold/extension-fmod/releases)). For browser deployment, splitting web builds into **`js-web`**, **`wasm-web`**, and **`wasm_pthread-web`**—paired with automatic runtime fallback and fixes for Emscripten `cwrap` and `_emscripten_asm_const_int` errors—gives web games a clean path to threaded Wasm audio without breaking embeds hosted without cross-origin isolation headers ([defold/extension-fmod Releases](https://github.com/defold/extension-fmod/releases), [Defold 1.12.1 Beta](https://forum.defold.com/t/defold-1-12-1-beta/82252)). Adding **`arm64-linux`** also improves parity for ARM Linux handhelds and SBCs.

## Relevance to ROC Arcade (`#28437`)

- **macOS & Browser QA Matrix**: Both the M4 Metal focus-freeze check and the `wasm-web` vs. `wasm_pthread-web` fallback matrix are captured in [LÖVE 12 macOS Metal M4 Smoke Test & Wasm Pthread Audio (Starter)](./love-12-macos-metal-m4-smoke-test-and-wasm-pthread-audio-starter.md).
- **ARM64 Linux Parity**: Defold's `arm64-linux` native extension support reinforces ARM64 Linux as a first-class arcade cabinet and handheld target.

## References

- [love2d/love Repository](https://github.com/love2d/love)
- [LÖVE Forum Topic #96869](https://love2d.org/forums/viewtopic.php?t=96869)
- [LÖVE Issue #2172: macOS Sequoia 15.7.3 M4 OpenGL / Metal Focus Freeze](https://github.com/love2d/love/issues/2172)
- [Defold 1.12.1 Beta Announcement](https://forum.defold.com/t/defold-1-12-1-beta/82252)
- [defold/extension-fmod Releases](https://github.com/defold/extension-fmod/releases)
