# Macroquad (`0.4.14`–`0.4.16`) & Miniquad (`0.4.11`, 2025–2026): Minimalist Rust/Wasm/Android Host Architecture & Soundness Trade-Offs

- **Slug**: `macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Miniquad Thin Wasm Bridge vs. `wgpu` & Sokol for ROC Arcade Host](./miniquad-thin-wasm-bridge-vs-wgpu-and-sokol-for-roc-arcade-host-2026.md)
  - [Sokol `sokol_gfx` Vulkan Resource Views & Zig/Rust Arcade Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
  - [`wgpu` & Naga Pure-Rust WebGPU/Vulkan/Metal/DX12 Layer](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

## 1. Executive Summary & Current State

**Miniquad** (`0.4.11`, Apache-2.0) and **Macroquad** (`0.4.14` Mar 20, 2025 → `0.4.15` May 20, 2026 → `0.4.16` Jul 30, 2026) form the minimalist, Raylib-inspired pure-Rust alternative to heavier engines like Bevy ([Macroquad on Docs.rs](https://docs.rs/crate/macroquad/latest), [Macroquad on Lib.rs](https://lib.rs/crates/macroquad), [Miniquad GitHub](https://github.com/not-fl3/miniquad)). Their core value proposition is **extreme compile-time speed** (~5s clean compile for `miniquad`, ~16s for `macroquad`), tiny dependency graphs (`miniquad =0.4.11`, `glam ^0.27`, `fontdue ^0.9`, `image ^0.24`, `quad-rand ^0.2.3`, optional `quad-snd ^0.2`), and single-file forkable platform backends.

## 2. Architecture & Design Trade-Offs

- **Miniquad Single-File Platform HAL**: Targets Windows (OpenGL 2.2/3), Linux (OpenGL 2.2/3, GLES2/3), macOS & iOS (Metal + GL/GLES — including recent 2026 Metal pass optimization collapsing consecutive same-target passes into one encoder), Android (GLES2/3 via `notfl3/cargo-apk` `cargo quad-apk`), and Wasm (WebGL1) ([Miniquad GitHub](https://github.com/not-fl3/miniquad)). Each OS backend is intentionally isolated in a copy-pasteable pure-Rust file so developers can patch hardware quirks without wrestling deep abstraction layers.
- **Zero-`wasm-bindgen` Wasm Architecture**: Instead of `wasm-bindgen`, `miniquad`/`macroquad` ship a hand-written minified JS loader (`gl.js` / `mq_js_bundle.js`) providing raw WebGL/input/audio imports to `wasm32-unknown-unknown`. Macroquad layers a **zero-dependency custom `async`/`await` executor** (no `futures-rs` or `tokio` on Wasm) solely to suspend `main()`'s stack across `next_frame().await` so native and browser loops share identical code.
- **Explicit Non-Goals**: Miniquad explicitly rejects Vulkan, DirectX 12, WebGPU, compute shaders, and compile-time GPU state type-safety in favor of low-end device reach and hackability.

## 3. Failure Modes, Security & Production Friction

- **Unresolved Rust Soundness Advisory (`GHSA-GG76-HG3V-5Q6C`)**: Published May 15, 2025 (CWE-416, Vulners score 7.2), affecting `macroquad <= 0.4.14` (tracked upstream in `not-fl3/macroquad#333`) with no upstream fix recorded at advisory publication: Macroquad's global context relies on improper mutable statics, risking aliasing/use-after-free soundness violations in safe Rust code ([Vulners GHSA-GG76-HG3V-5Q6C](https://vulners.com/github/GHSA-GG76-HG3V-5Q6C), [OX Security](https://www.ox.security/ox-radar/cve/GHSA-GG76-HG3V-5Q6C/)).
- **`wasm-bindgen` Ecosystem Friction**: Community production reports (Dec 2025–Mar 2026) highlight that integrating web-oriented Rust crates requiring `wasm-bindgen` (such as `matchbox_socket` for WebRTC or `gilrs` for gamepads) requires fragile glue scripts ([r/rust_gamedev 2-Year Retrospective](https://www.reddit.com/r/rust_gamedev/comments/1pc9wyv/macroquad_after_2_years_of_mostly_fulltime_rust/)).
- **Coupled Global State & Headless Limits**: Because `macroquad` stores rendering/window state globally, ecosystem crates like `macroquad-tiled` couple map loading to the renderer, making headless server-side simulation or deterministic CI testing awkward; developers also report runtime window-resize bugs and lack of compute shaders.
- **WebGL1 Default**: Official Wasm support still centers on WebGL1 (WebGL2 and `RGBA16F` textures have often required community forks).

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm**: Produces very small `.wasm` artifacts with zero `wasm-bindgen` CLI step, ideal for instant-load arcade embeds on Cloudflare Pages/Workers.
- **Android**: `cargo quad-apk` (via Docker `notfl3/cargo-apk`) builds APKs with zero code changes and `adb` log forwarding, though teams targeting modern Google Play 16 KB page-size requirements must verify NDK/toolchain alignment in the container.
- **Nix**: Miniquad ships a `shell.nix` for reproducible Linux dev environments.

## 5. Concrete Relevance to Our Projects (`ROC Arcade`, `id`, `Super`, `Launchpad`)

- **What to Borrow**: Miniquad's **hand-written minimal JS import bridge** (avoiding `wasm-bindgen` bloat for pure-Wasm cartridges) and **single-file OS backend readability** are strong inspirations for a lean ROC Arcade host.
- **What to Avoid**: Do **not** adopt `macroquad` as the core ROC Arcade host runtime due to `GHSA-GG76-HG3V-5Q6C` global mutable static soundness risks, lack of headless simulation separation, and absence of Vulkan/WebGPU/compute. Prefer `wgpu` + `SDL3` (or `sokol`) with explicit context passing.

## 6. Primary Citations

- [`not-fl3/miniquad` Repository & Goals](https://github.com/not-fl3/miniquad)
- [`macroquad 0.4.16` Docs.rs Crate Metadata](https://docs.rs/crate/macroquad/latest)
- [`macroquad` Version History on Lib.rs](https://lib.rs/crates/macroquad)
- [GHSA-GG76-HG3V-5Q6C: Macroquad Soundness Issues (May 15, 2025)](https://vulners.com/github/GHSA-GG76-HG3V-5Q6C)
- [2-Year Fulltime Rust Gamedev Retrospective on Macroquad (Dec 2025)](https://www.reddit.com/r/rust_gamedev/comments/1pc9wyv/macroquad_after_2_years_of_mostly_fulltime_rust/)
