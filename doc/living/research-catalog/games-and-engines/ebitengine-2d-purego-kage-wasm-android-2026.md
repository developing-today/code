# Ebitengine (v2.10.0, Sep–Dec 2026): Pure-Go Desktop Builds, Application Virtualization (`exp/vmhost`), Kage Shader Precompilation, and Cross-Platform 2D Arcade Architecture

- **Status**: `r2` (Deep Research)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Kage vs. WGSL for 2D Arcade Shaders & Precompilation (Starter)](./kage-vs-wgsl-2d-arcade-shaders-starter.md)
  - [ROC Arcade Tilemap Schema & Hot-Reload Pipeline (Starter)](./roc-arcade-tilemap-schema-and-hot-reload-starter.md)
  - [ROC Arcade WASM-4 Inspired Memory-Mapped Cartridge ABI](./roc-arcade-wasm4-inspired-memory-mapped-cartridge-abi.md)

## 1. Executive Summary & Scope

Ebitengine (formerly Ebiten, Apache 2.0) is a minimalist, code-first 2D game engine for Go built around a three-method `Game` interface (`Update`, `Draw`, `Layout`), automatic sprite batching, automatic texture atlasing, and the Go-syntax **Kage** shading language. With **`v2.10.0`** (released September 8, 2026, requiring Go `1.25+`), Ebitengine achieved **100% pure-Go (zero-Cgo) builds across all desktop platforms** (Windows, macOS, Linux, and BSD via `ebitengine/purego`), introduced **Application Virtualization (`exp/vmhost`)** for embedding games and running headless/AI-agent input-injection tests, added experimental **shader precompilation (`exp/shaderprecomp`)**, and shipped `text/v2` color emoji and bidirectional text improvements.

## 2. Architecture & Design Mechanics

- **Minimal Immediate-Mode-Style 2D Loop**: Every Ebitengine game implements `Update() error` (fixed-timestep logic, default 60 TPS), `Draw(screen *ebiten.Image)`, and `Layout(outsideWidth, outsideHeight int) (int, int)`. Offscreen `*ebiten.Image` targets are automatically packed into internal texture atlases and draw calls are batched transparently to minimize GPU state switches.
- **Zero-Cgo Desktop Layer (`ebitengine/purego`)**: Instead of linking C headers via Cgo, Ebitengine dynamically loads native OS graphics/windowing/audio libraries (`Metal`, `OpenGL`, `DirectX`, `Cocoa`, `X11`/`Wayland`, `oto` audio) at runtime via `purego` (assembly-backed C ABI trampolines in Go). As of `v2.10.0`, Windows, macOS, Linux, and BSD all compile with `CGO_ENABLED=0`.
- **Kage Shading Language & Precompilation**: Kage is a Go-subset fragment shader language transpiled internally to GLSL, HLSL, MSL, or WGSL depending on the active graphics backend. `v2.10.0` introduced `exp/shaderprecomp` to precompile Kage shaders ahead of time and cut first-frame/scene-load hitching.
- **Application Virtualization (`exp/vmhost`)**: A standout `v2.10.0` architectural primitive allowing an Ebitengine game to execute as a guest controlled by a host program. The host can inject synthetic keyboard/mouse/gamepad inputs and capture rendered frames and audio buffers—enabling both embedded mini-games inside larger applications and **headless automated testing** (including CI regression tests and AI-agent gameplay loops) via an opt-in build tag.
- **Late-2026 Refinements (Oct–Dec 2026)**: Upstream `main` commits following `v2.10.0` added pinch and rotation touch gesture APIs (`#4003`), Android `SONAME` forwarding to `gomobile` (`#4077`), single-pass default final screen drawing, texel rounding fixes for linear/pixelated filtering (`#4084`), and clarified blend formula defaults (`#4091`).

## 3. History & 2025–2026 Evolution

- **2013–2022**: Created by Hajime Hoshi; reached `v2.0.0` (Oct 2020), added Nintendo Switch support (Jun 2021), and rebranded from Ebiten to Ebitengine (May 2022).
- **2023–2025**: Expanded `text/v2`, `vector`, `colorm`, and `purego` on Windows/macOS, laying the groundwork to eliminate Cgo on Linux/BSD as well.
- **September 8, 2026 (`v2.10.0`)**: Shipped full Pure Go desktop support (macOS + Linux + BSD Cgo-free), `exp/vmhost` application virtualization / headless testing, `exp/shaderprecomp`, and `text/v2` color emoji + bidi + expanded IME.
- **Late 2026**: Continued mobile/gesture hardening (`ebitenmobile` Android `SONAME`, pinch/rotation gestures, `ebitengine/gomobile` fork) and console support (Nintendo Switch public; PS5 and Xbox limited/in negotiation).

## 4. Design Trade-Offs & Failure Modes

| Dimension                         | Strength                                                                  | Trade-Off / Failure Mode                                                                                                                                       |
| :-------------------------------- | :------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pure Go (`purego`) Desktop**    | Zero C toolchain needed; effortless cross-compilation from Linux/Nix      | Still relies on OS dynamic libraries at runtime; mobile (Android/iOS) and consoles (Switch/PS5/Xbox) still require Cgo                                         |
| **Go GC & Runtime**               | Fast iteration, memory safety, goroutines, single binary                  | Garbage-collector pauses require pooling/zero-alloc discipline in tight 60–120 FPS arcade loops; Wasm binaries include the Go runtime (~2–10+ MB uncompressed) |
| **2D-Only, No Visual Editor**     | Tiny API surface, zero editor bloat, clean Git diffs                      | Requires external level/asset tools (Tiled, LDtk, Aseprite); 3D is unsupported beyond manual triangle/shader tricks                                            |
| **Automatic Atlas & Pixel Reads** | High sprite throughput without manual batching                            | `ReadPixels` / `At` calls force GPU-CPU sync stalls and can block if mishandled (upstream explicitly documented blocking pixel-read pitfalls in late 2026)     |
| **`exp/vmhost` Virtualization**   | First-class headless testing, replay verification, and AI-agent harnesses | Experimental API surface (`exp/`); requires opt-in build tags and host-side orchestration                                                                      |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - `v2.10.0` (Sep 8, 2026) requires Go `1.25+` and delivers Pure Go desktop builds (macOS/Linux/BSD without Cgo), `exp/vmhost` application virtualization/headless testing, `exp/shaderprecomp`, and `text/v2` color emoji ([Ebitengine v2.10.0 Blog](https://ebitengine.org/en/blog/v2.10.0.html)).
  - Platform support matrix (WebAssembly; Cgo-required iOS, Switch, limited PS5/Xbox), Apache 2.0 license, and late-2026 commits (`#4003`, `#4077`, `#4084`, `#4091`) are directly verified in [`hajimehoshi/ebiten`](https://github.com/hajimehoshi/ebiten) and [`github.com/ebitengine`](https://github.com/ebitengine).
- **Community / Qualitative Observations**:
  - Community discussion on `v2.10.0` highlights `exp/vmhost`'s suitability for automated input-sequence replay and AI agents while noting that pure-Go GUI tooling built atop Ebitengine is still maturing ([r/golang thread](https://www.reddit.com/r/golang/comments/1waj6sj/ebitengine_v2100_released_a_2d_game_engine_for_go/)).
- **Speculation / Open Questions**:
  - Timeline for stabilizing `exp/vmhost` and `exp/shaderprecomp` out of `exp/`, and when Xbox/PS5 access will open broadly.

## 6. Cross-Platform, Wasm & Android Implications

- **WebAssembly**: Compiles to browser Wasm via standard `GOOS=js GOARCH=wasm`, sharing the exact same Go game code as desktop. Payload size is larger than Rust/Zig/WASM-4 cartridges due to the Go runtime, so gzip/Brotli compression on Cloudflare Pages/R2 is essential.
- **Android**: Supported via `cmd/ebitenmobile` and the `ebitengine/gomobile` fork (with late-2026 `#4077` passing Android `SONAME` properly for modern NDK/16 KB page-size packaging compliance).
- **Nix / Reproducible Builds**: Zero-Cgo desktop builds in `v2.10.0` dramatically simplify Nix derivations and cross-compilation on Linux CI runners without maintaining macOS/MinGW C cross-toolchains.

## 7. Relevance to `developing-today/code` (`ROC Arcade #28437`, `Roc`, `Launchpad`)

- **Host-Controlled Arcade Virtualization Blueprint (`exp/vmhost`)**: Ebitengine's `exp/vmhost` pattern—running a game as a guest with deterministic input injection, frame capture, and audio capture—is an ideal architectural blueprint for **ROC Arcade (`#28437`)** cartridge harnesses, automated golden-frame CI tests, attract-mode thumbnails, and AI-agent playtesting.
- **Pure-Binary Distribution**: Demonstrates how a single-language 2D engine can target desktop, Wasm, and Android while keeping the core API tiny enough to fit in a single mental model.

## 8. Primary Citations

1. [Ebitengine v2.10.0 Release Announcement (Sep 8, 2026)](https://ebitengine.org/en/blog/v2.10.0.html)
2. [hajimehoshi/ebiten GitHub Repository](https://github.com/hajimehoshi/ebiten)
3. [Ebitengine GitHub Organization (`purego`, `oto`, `debugui`, `gomobile`)](https://github.com/ebitengine)
4. [Ebitengine v2.10.0 Community Discussion (r/golang, Sep 2026)](https://www.reddit.com/r/golang/comments/1waj6sj/ebitengine_v2100_released_a_2d_game_engine_for_go/)
