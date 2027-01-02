# Ebitengine v2.10 (v2.10.0–v2.10.7, Sep–Dec 2026): Pure Go Desktop, Application VM (`exp/vmhost`) & Shader Precompilation

- **Slug**: `ebitengine-v210-2026-go-2d-retro-engines-purego-and-wasm-mobile-2026`
- **Category**: 2D Game Engines, Headless VM Hosts & Cross-Platform Retro Runtimes
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Ebitengine `exp/vmhost` Guest Protocol & Headless Agent Testing for ROC Arcade Starter](./ebitengine-vmhost-guest-protocol-for-roc-arcade-starter.md)
  - [SDL3 3.4 (2026): SDL_GPU API, App Callbacks, Vulkan/D3D12/Metal & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [TIC-80 1.4.1: WebGPU Player, Sokol Wasm, PCM Channel & Zig 0.17 (2026)](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

**Ebitengine `v2.10.0`** (released Sep 8, 2026, patched through **`v2.10.7`** on Dec 8, 2026; requires **Go `1.25+`**, Apache-2.0) represents a major architectural inflection point for lightweight 2D engines ([Ebitengine 2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html), [pkg.go.dev/ebiten/v2](https://pkg.go.dev/github.com/hajimehoshi/ebiten/v2)). Its three headline additions—**Cgo-free PureGo desktop builds** across macOS/Linux/BSD/Windows, **out-of-process Application Virtualization (`exp/vmhost`)** for embedding and headless AI-agent testing, and **Kage shader precompilation (`exp/shaderprecomp`)**—directly mirror core design problems in the **ROC Arcade Catalog (`#28437`)** and `id` game-world hosts.

## 2. Core Architectural Changes in v2.10

| Feature                                                                    | Mechanism & Issues                                                                                                                                                                                                                             | Constraints & Trade-Offs                                                                                                                                                                                                                                          |
| -------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure Go Desktop (`#1162`, `#2284`)**                                     | macOS and Linux/BSD now call OS/window/graphics/audio shared libraries via **PureGo** (matching Windows), removing Cgo and C compiler/header build deps                                                                                        | Runtime system libraries (X11/Wayland, graphics, audio) are still needed on Linux; **mobile (Android/iOS) and some consoles still require Cgo** ([2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html))                                             |
| **Application Virtualization / VM (`exp/vmhost`, `#3438`)**                | Guest app runs in a separate process (`ebitenginevmguest` build tag + `EBITENGINE_VM_ENDPOINT`, or `RunGameOptions.VMGuestEndpoint`); host sends input, steps ticks, executes draw commands on host GPU, and receives per-player audio streams | Deliberately opt-in to prevent unauthorized manipulation; **desktop-only**; host still requires a GPU (no software renderer for GPU-less CI); host and guest must match Ebitengine versions ([2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html)) |
| **Shader Precompilation (`exp/shaderprecomp`, `#2861`, `#3157`, `#3035`)** | `shadercollector` gathers Kage shaders across dependencies and emits per-backend sources + `SourceID`s; DirectX/Metal compile offline to binaries                                                                                              | OpenGL still relies on GPU driver runtime GLSL compilation/linking; `SourceID` can change across Ebitengine versions so precompiled shaders must be regenerated on upgrades ([2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html))                 |
| **Linux `fbdev` + EGL (`#3491`)**                                          | Renders directly to Linux framebuffer + EGL without X11 or Wayland                                                                                                                                                                             | Targets dedicated retro handhelds and arcade kiosks without a desktop compositor ([2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html))                                                                                                            |
| **Text, IME & Allocation Hygiene**                                         | `text/v2` color emoji, bidi fixes, `LazyGlyph` deferred rasterization (`#3450`); `exp/textinput.Composer` on Linux/Android/iOS (`#3446`); `RecyclableSubImage()` / `Recycle()` (`#3418`, `#3423`)                                              | Reduces GC pressure and draw calls in 60+ FPS retro UIs ([2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html))                                                                                                                                     |

## 3. Patch-Release Stability Lessons (`v2.10.1`–`v2.10.7`)

The seven point releases between Sep 10 and Dec 8, 2026 highlight recurring cross-platform 2D host failure modes ([2.10 Release Notes](https://ebitengine.org/en/documents/2.10.html)):

- **Hidden/Occluded Window OOM (`v2.10.1`, `#3686`)**: Unbounded memory growth while a desktop window was hidden, minimized, or fully covered caused OOM crashes or restore freezes.
- **macOS 13 Ventura Regression (`v2.10.2`, `#3704`)**: PureGo/Metal startup segfault on older macOS 13.1 hosts ([ebiten#3704](https://github.com/hajimehoshi/ebiten/issues/3704)).
- **Android OpenGL Context Loss & Suspend Hangs (`v2.10.0`, `#3215`, `#3327`, `#3334`)**: Required reworking GPU resource restoration to retain less drawing history while surviving mobile lifecycle suspends.
- **TPS/Refresh-Rate Harmonic Stutter (`v2.10.6`, `#4015`)**: Uneven update timing when display refresh rate was near an integer multiple/divisor of TPS.
- **Cross-Goroutine `WritePixels` VSync Stall (`v2.10.7`, `#4103`)**: Off-game-thread `WritePixels` waited for the next screen refresh.

## 4. Relevance to ROC Arcade Catalog (`#28437`), `id` & `launchpad`

- **Blueprint for ROC Arcade Host-Guest Isolation**: Ebitengine's `exp/vmhost`—where a guest process emits draw commands and audio streams while the host controls ticks and input—is a directly transferable pattern for embedding Roc arcade cartridges inside `id` and driving deterministic headless AI-agent playtests (Ebitengine even ships a `run-ebitengine-app-headless` `SKILL.md`).
- **Pre-Bake Offline Shaders + Track `SourceID`s**: Adopting a `shadercollector`-style manifest and version-stamped shader IDs avoids runtime shader stutter on Windows/macOS/Android.
- **PureGo vs. Rust/Zig Hosts**: While Go + PureGo simplifies desktop cross-compilation, mobile/Wasm still pay Go's GC and Cgo-on-mobile costs—reinforcing Rust/Roc/Wasm for `id` and `launchpad` while borrowing Ebitengine's ultra-minimal `Update`/`Draw`/`Layout` ergonomics ([r/golang Ebitengine in 2026](https://www.reddit.com/r/golang/comments/1yf1u89/ebitengine_in_2026_a_2d_game_engine_for_go/)).

## 5. Primary Citations

- [Ebitengine 2.10 Release Notes (`v2.10.0`–`v2.10.7`, Sep–Dec 2026)](https://ebitengine.org/en/documents/2.10.html)
- [ebiten package documentation — pkg.go.dev](https://pkg.go.dev/github.com/hajimehoshi/ebiten/v2)
- [hajimehoshi/ebiten #3704 (v2.10 macOS Ventura 13.1 segfault)](https://github.com/hajimehoshi/ebiten/issues/3704)
- [Ebitengine in 2026 discussion — r/golang (Dec 7, 2026)](https://www.reddit.com/r/golang/comments/1yf1u89/ebitengine_in_2026_a_2d_game_engine_for_go/)

## Living Roc Host ABI Cross-Reference

Rust/Roc/Wasm 2D game loops under `pkgs/id/` (contrasted with Go/Ebitengine's `Update`/`Draw`/`Layout`) run over host platforms implementing the living Roc host ABI contracts audited at `40a4b5a5469e`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
