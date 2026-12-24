# PPSSPP (`1.19`–`2.0.2`, 2025–2026): PSP Firmware/XMB, LLE Media Engine, Unified IR JITs, SDL3, Native Metal, Oboe on Android 17, and Ad-Hoc Relay

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane1-b045-v1`
- **Last Verified**: 2026-12-23
- **Issue References**: `Refs #20785`, `Refs #28437`

## Executive Summary

Between June 2025 and December 22, 2026, [PPSSPP](https://www.ppsspp.org/news/)—the flagship cross-platform PlayStation Portable emulator—delivered a generational leap from `1.19` through **`2.0`** (December 9, 2026), **`2.0.1`** (December 16, 2026), and **`2.0.2`** (December 22, 2026). The **`2.0`** milestone transforms PPSSPP from a purely high-level emulated (HLE) game launcher into a full PSP system runtime capable of installing official firmware, booting the **XMB** (including ARK-5 CFW), running **LLE** `sceFont`/`sceMp4`/`sceMpeg` libraries, playing **PS1 games via POPS** (PSN EBOOTs and `cue/bin`/`CHD`) on a new Media Engine implementation, and unifying all CPU backends onto **IR-based JITs** validated by a cross-architecture fuzzer ([PPSSPP News](https://www.ppsspp.org/news/); [PPSSPP News Archive](https://www.ppsspp.org/news/archive/)).

For `developing-today/code` and the **ROC Arcade Catalog (`#28437`)**, PPSSPP `2.0.x` is an exemplary production reference for portable game-host engineering: **SDL3 + Wayland-only Linux**, **native Metal on iOS/macOS**, **Oboe (AAudio) + Android 17 + dual-screen TV mode**, background-thread save states, WebSocket/`ImDebugger` tooling, and RetroAchievements (`rcheevos`) integration.

## Release Progression (`1.19` -> `1.20.x` -> `2.0.2`)

| Release                 | Date                    | Headline Milestones                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| :---------------------- | :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.19`** (`1.19.3`)   | 2025-06-05 (2025-07-14) | Rewritten `sceAtrac`, built-in **Infrastructure multiplayer** with automatic DNS for revival servers, cross-platform **`ImDebugger`** (ImGui), software depth buffer for lens flares, per-module HLE disable (`sceCcc`/`scePsmf`), final major release with D3D9 ([PPSSPP 1.19 Announcement](https://www.reddit.com/r/emulation/comments/1l47p1u/ppsspp_v119_announcement_and_progress_report_june/))                                                                                                                                                          |
| **`1.20.1` – `1.20.4`** | 2026-03 to 2026-05-16   | Portrait mode, customizable/dynamic Ad-Hoc server list & live status UI, OpenGL multitouch fixes ([PPSSPP News Archive](https://www.ppsspp.org/news/archive/); [App Store Changelog](https://apps.apple.com/be/app/ppsspp-psp-emulator/id6496972903?l=fr-FR&platform=ipad))                                                                                                                                                                                                                                                                                    |
| **`2.0`**               | 2026-12-09              | **PSP Firmware & XMB boot**; **LLE** video/fonts (`sceVideocodec`, `sceFont`); **Media Engine + POPS PS1 playback** (`cue/bin`, `CHD`, EBOOT); **old x86-64/ARM64/ARM32 JITs removed** in favor of faster unified **IR JITs** + cross-backend fuzzer; bit-exact VFPU math; **SDL3** on Linux (Qt removed); **native Metal** on iOS/macOS (OpenGL/MoltenVK dropped on iOS); **Android Oboe (AAudio) + Android 17 + TV mode**; Quest single-pass Vulkan VR; UDP (ENet) Ad-Hoc relay; background-thread save states ([PPSSPP News](https://www.ppsspp.org/news/)) |
| **`2.0.1` – `2.0.2`**   | 2026-12-16 & 2026-12-22 | Rapid stabilization: fixed Vulkan centroid-sampling perf regression on mobile GPUs, "Fast memory off" perf drop, UWP x86-64 masked-memory IR-JIT crash, AYN Thor/Odin dual-screen misdetection, older iOS Metal startup & overlays, savestate loading bugs, and double-speed ad-hoc games ([PPSSPP News](https://www.ppsspp.org/news/))                                                                                                                                                                                                                        |

## Architecture & Engineering Lessons

### 1. Unified IR JIT & Cross-Architecture Determinism

- PPSSPP `2.0` deleted its legacy hand-written x86-64, ARM64, and ARM32 JITs (`#22563`, `#22564`), standardizing on a shared **IR-based JIT** and interpreter plus a **cross-backend CPU fuzzer** (`#22551`–`#22558`). Combined with bit-exact VFPU dot products and special functions (`sin`, `cos`, `exp`) across x86-64 and ARM64, this eliminated long-standing PC-vs-Android multiplayer desyncs ([PPSSPP News](https://www.ppsspp.org/news/)).
- JIT bookkeeping no longer overwrites game code in PSP RAM (`#22494`), fixing self-checking games and savestate crashes.
- **Timing & Latency**: "Force real clock sync" was reworked into **"Low-latency CPU timing"** (`#22838`, `#23026`), lowering audio and network latency without busy-spinning a CPU core.

### 2. Platform Backends: SDL3, Native Metal, Oboe & Vulkan

- **Linux**: Migrated to **SDL3** (`#21838`), prefers Wayland (including Wayland-only builds without X11, `#23198`), dropped the Qt frontend (`#22053`), and bundles `PPSSPPHeadless` in the AppImage (`#22733`).
- **Apple (iOS/macOS)**: New native **Metal** backend (`#22659`); iOS dropped OpenGL and MoltenVK entirely, raising minimum floors to iOS 15 and macOS 12.
- **Android**: Switched audio to **Oboe (AAudio)** with automatic output-device switching and OpenSL ES fallback on Android TVs (`#22485`, `#22766`), added **Android 17** support (`#21836`, `#22614`), custom Vulkan driver loading on Mali/Turnip, and **TV Mode** (rendering on external display while controls stay on the phone, mirrored on iOS via AirPlay).
- **Graphics Accuracy vs. Cost**: Reworked vertex transform/viewport/culling (`#21715`, `#21752`), moved software depth rasterization to a worker thread (`#22602`), made the software renderer near bit-exact and ~2x faster on ARM (`#22433`), and removed hardware tessellation/skinning because CPU paths are now fast enough.

### 3. Multiplayer, Tooling & Failure Modes

- **Ad-Hoc & Infrastructure Netplay**: Reworked against hardware tests on paired real PSPs; added a **UDP (ENet) relay mode** (`#22549`) integrated directly into the built-in ad-hoc server (`#22831`).
- **Debugger & Preservation**: Thread-safe **WebSocket debugger** (`#21984`), ELF line numbers & demangled C++ symbols, `ImDebugger`, background-thread save states (`#22667`), bezel overlay images, and RetroAchievements + Discord Rich Presence.
- **2.0 Regression Lesson**: Even with extensive automated tests, `2.0` initially shipped a mobile Vulkan slowdown (accidentally enabling centroid sampling without MSAA) and a UWP masked-memory IR-JIT crash—demonstrating why ROC Arcade hosts need mid/high-range mobile GPU benchmarks alongside low-end device tests ([PPSSPP News](https://www.ppsspp.org/news/)).

## Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Cross-Platform Host Blueprint**: PPSSPP's convergence on **SDL3 (Wayland-first)**, **Oboe (AAudio) on Android**, **native Metal on Apple**, and **background-thread save states** directly informs our ROC Arcade host shell alongside [SDL3 3.4](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md) and [wgpu & Naga](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md).
2. **Cross-Architecture Determinism Fuzzing**: Running a differential fuzzer across x86-64, ARM64, and Wasm backends—plus bit-exact math checks—is directly reusable for ROC Arcade rollback netplay ([GGRS & Matchbox WebRTC](./ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md)).

## Related Research

- **Companion `r1` Starter**: [PPSSPP `2.0` IR-JIT Fuzzer, SDL3 & Oboe Android Lessons for ROC Arcade Host (2026)](./ppsspp-20-ir-jit-fuzzer-sdl3-and-oboe-android-lessons-for-roc-arcade-host-2026.md)
- **Existing Lane 1 Cross-Links**:
  - [SDL3 3.4 (2026): SDL_GPU API, App Callbacks, Vulkan/D3D12/Metal & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [RetroAchievements & `rcheevos` (2025–2026)](./retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md)
  - [Dolphin 2603–2609 (2026): Triforce Arcade Mainline & Android Vulkan](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
  - [Flycast v2.5–v2.7 (2025–2026): Dreamcast/NAOMI Multiscreen & GGPO](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
