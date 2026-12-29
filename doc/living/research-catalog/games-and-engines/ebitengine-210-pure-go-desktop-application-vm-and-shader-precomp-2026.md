# Ebitengine v2.10.0 (Sept 2026 Refresh): Pure Go Desktop (Zero Cgo), Application Virtualization (VM) & Shader Precompilation

- **Slug**: `ebitengine-210-pure-go-desktop-application-vm-and-shader-precomp-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [Ebitengine 2D: purego, Kage, Wasm & Android (2026)](./ebitengine-2d-purego-kage-wasm-android-2026.md)
  - [Starter: Kage vs. WGSL 2D Arcade Shaders](./kage-vs-wgsl-2d-arcade-shaders-starter.md)
  - [Raylib 5.5 to 6.0: CPU Software Renderer, Platform Memory & CLI Config](./raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md)
  - [Starter: Ebitengine v2.10 Application VM Host-Guest Harness for ROC Arcade](./ebitengine-210-application-vm-host-guest-harness-for-roc-arcade.md)

## Executive Summary

Released **September 8, 2026** (requiring **Go 1.25+**), **Ebitengine `v2.10.0`** crossed two architectural milestones that map almost 1-to-1 onto **ROC Arcade Catalog (`#28437`)** host design ([Ebitengine v2.10.0 Release Notes](https://ebitengine.org/en/blog/v2.10.0.html)):

1. **Application Virtualization (VM)**: An Ebitengine game can now run as a **guest controlled by a host**, enabling embedding games inside another application and deterministic **headless automated testing** (with input injection plus framebuffer and audio capture) via an opt-in build tag explicitly designed for both test suites and **AI agents**.
2. **100% Pure Go on All Desktop Platforms**: macOS, Linux, BSD, and Windows builds no longer require **Cgo** at all — completing Ebitengine's multi-year `purego` migration so cross-compilation across desktop OSes works with a stock Go toolchain alone.
3. **Shader Precompilation & Rich Text**: Experimental `exp/shaderprecomp` cuts runtime Kage shader compilation stutter, while `text/v2` adds color emoji rendering, improved bidirectional (BiDi) text layout, and broader IME support.

## Architecture & Evolution

### Pure Go Across Every Desktop Target (Verified)

- Historically, Windows was pure Go in Ebitengine, while macOS (Cocoa/Metal) and Linux/BSD (X11/Wayland/OpenGL/ALSA) relied on Cgo bindings, breaking simple `GOOS=... GOARCH=... go build` cross-compilation and complicating Nix/CI toolchains.
- In `v2.10.0`, Hajime Hoshi completed the **Cgo-free desktop backend** across macOS, Linux, and BSD ([Ebitengine v2.10.0](https://ebitengine.org/en/blog/v2.10.0.html)). Combined with Go's standard Wasm target and mobile bindings, a single Go 1.25+ toolchain now cross-compiles desktop arcade binaries without host C toolchains or sysroots.

### Application Virtualization (VM) — Host/Guest Execution Model (Verified)

- **Design**: Decouples the game loop (`Update`/`Draw`) from OS windowing and audio hardware by virtualizing the Ebitengine runtime into a guest instance driven by a host controller.
- **Capabilities**:
  - **Host Embedding**: Run multiple or embedded 2D games inside a parent desktop/launcher UI (analogous to an arcade cabinet frontend or multi-game launcher).
  - **Headless Deterministic Testing & AI Agents**: Using an opt-in build tag, test runners or AI agents can step the guest without a display server, **inject synthetic inputs**, and **capture rendered frames and audio buffers** directly in memory for golden-frame or regression verification.

### Rendering & Text Pipeline (Verified)

- **`exp/shaderprecomp`**: Experimental package to precompile Kage shaders ahead of time, trimming first-frame hitching and startup latency on mobile/desktop GPUs.
- **`text/v2` Color Emoji & BiDi**: Brings native color emoji rendering, stronger bidirectional script handling, and wider IME input support for internationalized game UIs and chat overlays.

## Design Trade-Offs & Failure Modes

| Dimension                        | Ebitengine v2.10.0                                                     | Raylib 6.0 (C)                            | Macroquad 0.4 (Rust)            |
| -------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------- | ------------------------------- |
| **Desktop Cross-Compile**        | Pure Go (zero Cgo on Win/macOS/Linux/BSD)                              | Requires C cross-compiler & platform SDKs | Rust + C/system libs per OS     |
| **Headless Testing / Embedding** | Built-in **Application VM** (input inject + frame/audio capture)       | `PLATFORM_MEMORY` CPU software renderer   | No native headless VM capture   |
| **GC & Frame Pacing**            | Go garbage collector (low-pause, still requires allocation discipline) | Manual memory (zero GC pauses)            | Ownership/RAII (zero GC pauses) |
| **Wasm Binary Size**             | Larger Go runtime (~2–6 MB uncompressed; smaller with TinyGo limits)   | Compact Emscripten Wasm                   | Compact Rust `wasm32`           |

- **Failure Modes & Caveats**:
  1. _`exp/shaderprecomp` Stability_: Marked experimental (`exp/`), meaning its API and cached bytecode format may break across minor `2.10.x`/`2.11` updates.
  2. _Go GC Allocation Discipline_: Even with headless VM capture and pure-Go desktop builds, per-frame heap allocations in 60 Hz `Update`/`Draw` loops can still induce minor GC jitter unless object pools and value slices are reused.
  3. _Wasm Size vs. ROC Arcade Budget_: Standard Go `wasm` binaries remain significantly heavier than Rust/Zig/Roc Wasm cartridges, making Ebitengine more relevant as an **architectural reference** for host virtualization than as a Wasm cartridge runtime itself.

## Benchmarks, Standards & Cross-Platform / Wasm / Android Implications

- **Cross-Platform**: Covers Windows, macOS, Linux, FreeBSD, WebAssembly, Android, iOS, and Nintendo Switch (commercial port). Zero-Cgo desktop builds eliminate `libX11`/`libasound`/Xcode SDK friction in CI and Nix sandboxes.
- **Headless CI & Agentic Verification**: Ebitengine `v2.10`'s opt-in VM build tag mirrors the exact headless golden-frame + audio capture loop needed for automated CI regression testing and AI-agent playtesting without Xvfb or GPU passthrough.

## Relevance to `developing-today/code` (ROC Arcade `#28437`, id, Nix)

- **ROC Arcade Host-Guest Contract**: Ebitengine `v2.10`'s **Application Virtualization (VM)** — specifically _host-controlled stepping + synthetic input injection + deterministic frame & audio buffer capture_ — validates our ROC Arcade cartridge/host boundary design (`doc/roc-arcade-program/`). Adopting an identical opt-in headless capture contract in the ROC Arcade Rust host lets CI and coding agents verify every cartridge in `#28437` without a windowing system.
- **Shader Precompilation Lesson**: Precompiling 2D CRT/scanline WGSL shaders during Nix build or asset packing avoids first-frame hitches on low-end Android and WebGPU browsers.

## Primary Citations

1. [Ebitengine v2.10.0 Released (Hajime Hoshi, Sept 8, 2026)](https://ebitengine.org/en/blog/v2.10.0.html) — Pure Go desktop (zero Cgo on macOS/Linux/BSD), Application Virtualization (VM), `exp/shaderprecomp`, `text/v2` color emoji/BiDi/IME, Go 1.25+ requirement.
2. [Ebitengine v2.10.0 Discussion (r/golang, Sept 8, 2026)](https://www.reddit.com/r/golang/comments/1waj6sj/ebitengine_v2100_released_a_2d_game_engine_for_go/) — Community release summary.
