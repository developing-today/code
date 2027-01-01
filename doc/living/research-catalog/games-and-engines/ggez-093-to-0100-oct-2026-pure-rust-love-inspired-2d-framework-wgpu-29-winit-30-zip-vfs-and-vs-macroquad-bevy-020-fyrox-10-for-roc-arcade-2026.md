# `ggez` `0.9.3` → `0.10.0` (Oct 2026): Pure-Rust LÖVE-Inspired 2D Framework (`wgpu ^29`, `winit ^0.30`, `zip ^8` VFS) vs. Macroquad, Bevy `0.20`, and Fyrox `1.0` for ROC Arcade

- **Catalog lane**: Games & Engines (Lane 1)
- **Batch**: `research-library-lane1-b204-v1`
- **Status**: `r2` deep-dive reference (verified against `ggez/ggez` GitHub, `docs.rs/ggez/latest` `0.10.0`, and Rust 2D ecosystem analyses as of December 2026)
- **Scope**: **`ggez` (`0.9.3` → `0.10.0`, MIT, released October 17, 2026)** — LÖVE2D-inspired pure-Rust `EventHandler` architecture, `wgpu ^29` + `winit ^0.30` + `rodio` + `glyph_brush` + `zip ^8` VFS stack, volunteer maintenance cadence, and desktop-first Wasm/Android limitations — contrasted against [Macroquad `0.4.16` / `miniquad`](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md), [Bevy `0.16`–`0.20`](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md), [Fyrox `1.0`](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md), [LÖVE `12`](./defold-113-to-114-and-love-12-late-2026-refresh.md), and [Rodio / `cpal`](./rodio-021-to-023-and-cpal-017-to-0182-2025-2026-native-pipewire-48khz-stream-clock-aaudio-audioworklet-and-vs-firewheel-kira-miniaudio-for-roc-arcade-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

**`ggez`** ("Rust library to create a Good Game Easily", MIT) is a pure-Rust, batteries-included 2D game framework modeled directly on **LÖVE (Love2D)** ([`ggez/ggez` GitHub](https://github.com/ggez/ggez)). After a multi-year quiet period following `0.9.3` (2023), **`ggez 0.10.0`** landed on **October 17, 2026**, modernizing its entire underlying Rust stack onto **`wgpu ^29`**, **`winit ^0.30`**, and **`zip ^8`** ([Docs.rs `ggez 0.10.0`](https://docs.rs/ggez/latest/ggez/conf/index.html)).

For **ROC Arcade (`#28437`)** and `developing-today/code`:

1. **Do NOT use `ggez` as the cross-platform ROC Arcade host**: `ggez` remains desktop-first (Windows/Linux/macOS) without first-class WebAssembly/browser or Android 16 KB target parity, and its intermittent volunteer release cadence introduces upgrade risk for a multi-target arcade platform. Keep our custom **SDL3 / `wgpu` Rust host** (or **Bevy `0.20`** for ECS titles) for production desktop + Wasm + Android shipping.
2. **Use `ggez 0.10.0` only for rapid desktop-only Rust 2D prototypes** where you want **LÖVE-style simplicity (`EventHandler::update` + `draw`)** _plus_ a modern **`wgpu ^29`** Vulkan/Metal/DX12 backend (avoiding Macroquad's OpenGL 3.3/WebGL2-only graphics ceiling and RenderDoc debugging blind spots).
3. **Borrow `ggez`'s LÖVE-inspired `.zip` VFS abstraction**: Seamless resource loading from either an unpacked development directory or a single `.zip` archive maps cleanly onto ROC Arcade's cartridge packaging model.

---

## 2. `ggez 0.10.0` Architecture & Technical Stack (October 2026)

| Layer                  | Crate / Technology in `ggez 0.10.0`    | Architectural Role & Trade-Off                                                                                                                                                                                               |
| :--------------------- | :------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Graphics**           | **`wgpu ^29`**                         | Hardware-accelerated 2D/3D rendering over Vulkan, Metal, and DX12; enables modern GPU debuggers (RenderDoc) unlike OpenGL-only frameworks ([`ggez::conf::Backend`](https://docs.rs/ggez/latest/ggez/conf/enum.Backend.html)) |
| **Windowing & Events** | **`winit ^0.30`**                      | Main-thread `EventHandler` callback loop (`update(&mut self, ctx)` + `draw(&mut self, ctx)`); zero ECS boilerplate                                                                                                           |
| **Audio**              | **`rodio`** (optional `audio` feature) | `.ogg`, `.wav`, and `.flac` playback; simple for desktop prototypes, but lacks sample-accurate beat clocks or deterministic rewind hooks ([`context.rs`](https://docs.rs/ggez/latest/src/ggez/context.rs.html))              |
| **Text & Fonts**       | **`glyph_brush`**                      | Built-in TTF font rendering without manual atlas plumbing                                                                                                                                                                    |
| **Virtual Filesystem** | **`zip ^8`** + local dirs              | Unified LÖVE-style resource VFS loading assets transparently from folders or `.zip` archives                                                                                                                                 |

### Known Limitations & Failure Modes

- **Desktop-Only Target Matrix**: `ggez`'s primary README and `docs.rs` builds target desktop OSes (Linux/Windows/macOS); browser WebAssembly and Android mobile lack first-class official support (historically spawning third-party forks like `good-web-game`).
- **Maintenance Cadence Risk**: Community retrospective analyses in late 2025/2026 noted `ggez` as intermittently maintained between `0.9.3` (2023) and `0.10.0` (Oct 2026), meaning upstream `wgpu`/`winit` major bumps can lag for long stretches ([r/rust_gamedev retrospective, Dec 2025](https://www.reddit.com/r/rust_gamedev/comments/1pc9wyv/macroquad_after_2_years_of_mostly_fulltime_rust/)).
- **No Built-In ECS, Physics, or Determinism Harness**: Intentionally unopinionated—teams bring their own state management (e.g., plain structs, `hecs`, or Rapier) and must wire fixed-timestep rollback manually.

---

## 3. Comparison Matrix: `ggez 0.10.0` vs. Macroquad vs. Bevy `0.20` vs. Fyrox `1.0`

| Dimension                         | `ggez 0.10.0` (MIT)                             | Macroquad `0.4.16` (MIT/Apache-2.0)                                                                                        | Bevy `0.20` (MIT/Apache-2.0)                      | Fyrox `1.0` (MIT)                    |
| :-------------------------------- | :---------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------ | :----------------------------------- |
| **Paradigm**                      | LÖVE-style `EventHandler` (`update`/`draw`)     | Immediate-mode async loop (`next_frame().await`)                                                                           | Data-driven parallel **ECS**                      | Scene-graph + full **Visual Editor** |
| **Graphics Backend**              | **`wgpu ^29`** (Vulkan/Metal/DX12)              | `miniquad` (OpenGL 3.3 / WebGL2; no compute shaders)                                                                       | **`wgpu`** (2D/3D, Solari raytracing, GPU-driven) | Custom 3D/2D PBR renderer            |
| **Compile Speed & Ergonomics**    | Fast; low conceptual overhead                   | **Fastest** compile & shortest "first rectangle" ([Comfy Blog, Dec 2025](https://comfyengine.org/blog/macroquad-vs-bevy/)) | Heavier compile & ECS learning curve              | Heavy engine + editor workflow       |
| **Wasm & Android Parity**         | **Weak** (desktop-first)                        | **Strong** (thin `miniquad` Wasm/Android, though `wasm-bindgen` glue is clunky)                                            | **Strong** (WebGPU/WebGL2 + Android)              | Multi-platform CLI export            |
| **Fit for ROC Arcade (`#28437`)** | Desktop-only 2D Rust prototypes & VFS reference | Fast Wasm/2D jam prototypes (watch `miniquad` soundness/OpenGL limits)                                                     | Full-featured Rust ECS arcade titles              | Editor-driven 3D/2D tools            |

---

## 4. Sources & References

1. [GitHub — `ggez/ggez`](https://github.com/ggez/ggez) — Verified pure-Rust LÖVE-inspired architecture, `wgpu` rendering, `winit` events, `rodio` audio (`.ogg`/`.wav`/`.flac`), `glyph_brush` TTF fonts, and folder/zip VFS.
2. [Docs.rs — `ggez 0.10.0` (`ggez::conf`)](https://docs.rs/ggez/latest/ggez/conf/index.html) — Verified `0.10.0` release date (October 17, 2026), MIT license, and dependency versions (`wgpu ^29`, `winit ^0.30`, `zip ^8`).
3. [Docs.rs — `ggez 0.10.0` (`ggez::conf::Backend`)](https://docs.rs/ggez/latest/ggez/conf/enum.Backend.html) — Verified `wgpu` first-class backend architecture.
4. [Comfy Engine Blog — Macroquad vs. Bevy for Your First 2D Game in Rust (Dec 2, 2025)](https://comfyengine.org/blog/macroquad-vs-bevy/) — Verified immediate-mode loop vs. ECS architectural trade-offs.
5. [r/rust_gamedev — Macroquad After 2 Years of Fulltime Rust Gamedev (Dec 2, 2025)](https://www.reddit.com/r/rust_gamedev/comments/1pc9wyv/macroquad_after_2_years_of_mostly_fulltime_rust/) — Verified real-world `ggez` maintenance cadence and Macroquad OpenGL/RenderDoc/`wasm-bindgen` trade-offs.

### Related Sibling Catalog References

- [Macroquad `0.4.16` & `miniquad 0.4.11` (2025–2026): Minimalist Rust Wasm/Android Host & Soundness Trade-Offs](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)
- [Bevy `0.16`–`0.20`: ECS Relationships, GPU-Driven Rendering, Solari & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [Fyrox `1.0` (March 2026): Editor-First Rust Game Engine, Scene Graph & Multi-Platform CLI Export](./fyrox-10-march-2026-editor-first-rust-game-engine-scene-graph-hot-reloading-and-multiplatform-cli-export-2026.md)
- [Defold `1.13`–`1.14` & LÖVE `12` Late-2026 Refresh](./defold-113-to-114-and-love-12-late-2026-refresh.md)
- [Rodio `0.21`–`0.23` & `cpal 0.17`–`0.18.2` vs. Firewheel, Kira & Miniaudio](./rodio-021-to-023-and-cpal-017-to-0182-2025-2026-native-pipewire-48khz-stream-clock-aaudio-audioworklet-and-vs-firewheel-kira-miniaudio-for-roc-arcade-2026.md)
