# Pyxel 2.5–3.0.8 (2025–Dec 2026): Rust Core, Pyxel Cube Software 3D, Wasm SIMD128, Headless Frame Runs & MML Audio

- **Slug**: `pyxel-25-to-308-2025-2026-rust-core-cube-3d-wasm-simd128-headless-and-mml-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [Pyxel 3.0 Headless Mode, `app2html` & Cube 3D Lessons for ROC Arcade (Starter)](./pyxel-30-headless-mode-app2html-and-cube-3d-lessons-for-roc-arcade-starter.md)
  - [Picotron 0.2–0.3 Beta Fantasy Workstation & 256K PNG Cartridges](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [WASM-4 & Firefly Zero WebAssembly Fantasy Consoles](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)

## 1. Architecture & Evolution (`2.5` -> `3.0.8`, Dec 2026)

Pyxel (`kitao/pyxel`, MIT license, ~18.7k GitHub stars) is a retro fantasy game engine for Python powered by a **Rust core** (`50.2%` Rust, `33.7%` Python via `pyo3 0.30.1`, `glow 0.18` OpenGL/WebGL, and `SDL2 2.32.10` with Wayland and KMSDRM embedded Linux drivers) ([kitao/pyxel GitHub](https://github.com/kitao/pyxel), [Pyxel CHANGELOG](https://github.com/kitao/pyxel/blob/main/CHANGELOG.md)).

- **Pyxel 3.0.0–3.0.8 Milestone (Nov–Dec 2026)**:
  - **Pyxel Cube (Software-Rendered 3D)**: Introduced in `3.0.0`, Pyxel Cube adds a retro software-rendered 3D pipeline with **Blockbench `5.2+` / GLB** model imports, 3D raycasting and swept collisions (capsules, spheres, rounded boxes), one-pixel model outlines (`3.0.4`), and full integration with Pyxel's 2D camera, clipping, palette swapping (`pal`), and dithering (`dither`)—joining the `2.7.8` pseudo-3D `blt3d`/`bltm3d` perspective blitters ([Pyxel CHANGELOG](https://github.com/kitao/pyxel/blob/main/CHANGELOG.md)).
  - **Headless Frame-Driven Execution (`2.7.10` -> `3.0.8`)**: `pyxel.init(..., headless=True)` executes the exact same frame loop as graphical mode with programmatic input injection (`2.8.9`), audio playback (`2.8.5`), and frame-driven headless runs (`3.0.8`), enabling deterministic automated regression tests and screenshot/GIF capture without a display server.
  - **Fixed-Point Chiptune, MML & Procedural BGM**: Audio synthesis uses **`blip_buf 0.2`** band-limited rendering, fixed-point amplitude and PCM mixing (`2.6.6`), **`symphonia 0.6`** PCM decoding, customizable wavetables (`Tone.sample_bits`, `Channel.detune`), strict MML validation (dropping pre-2.0 legacy MML in `3.0.0`), and deterministic procedural BGM generation (`gen_bgm` seeded via `rand_xoshiro 0.8.2`).
  - **256-Color Extended Palettes & Custom Fonts**: Expanded maximum palette size to 256 colors (`2.8.5`), added TTF/OTF font rendering (`2.6.0`), `u16` tilemap coordinates (`2.8.8`), and built-in **MCP server** support for AI-assisted game authoring (`2.7.3`).

## 2. Cartridge Packaging, WebAssembly & Mobile Web

- **Single-File Distribution**: Games package into `.pyxapp` zip archives (with path-traversal guards added in `2.9.1`), standalone executables (`app2exe` via PyInstaller), or self-contained web pages (`pyxel app2html`) pinned to official versioned web runtimes hosted on `kitao.dev` ([Pyxel CHANGELOG](https://github.com/kitao/pyxel/blob/main/CHANGELOG.md), [Pyxel Web Notes](https://ateliereclair.blog.fc2.com/blog-category-152.html)).
- **Wasm SIMD128 & Pyodide `314.0.8`**: Pyxel Web compiles its Rust core with **Wasm SIMD128** (`2.9.5`) and Emscripten `5.0.3`, shipping verified WebAssembly wheels on Pyodide `314.0.8` (`3.0.3`–`3.0.8`).
- **Mobile Browser Ergonomics**: Ships a built-in virtual gamepad with improved diagonal tracking and short-tap detection (`3.0.0`), disables mobile pinch/double-tap zoom (`2.6.2`), sets a `1024`-sample web audio buffer (`2.6.1`) to avoid Android browser audio stutter, and includes browser-native tools (**Pyxel Code Maker** for Gist/ZIP projects and **Pyxel MML Studio** generating QR codes to share chiptune tracks).

## 3. Design Trade-offs & Failure Modes

| Dimension                 | Verified Fact                                                                                                                               | Trade-off / Failure Mode                                                                                                                                                                                                    |
| :------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Runtime Weight on Web** | Pyxel Web bundles Python via **Pyodide `314.0.8`** + Wasm wheel ([Pyxel CHANGELOG](https://github.com/kitao/pyxel/blob/main/CHANGELOG.md)). | Much heavier initial cold-start payload than pure-Wasm cartridges (`WASM-4` 64 KB or Roc/Rust `wasm32`), though cached cleanly via `kitao.dev` CDN.                                                                         |
| **Python Host Overhead**  | Core rendering/audio is Rust (50.2%), but gameplay loops run in CPython (`3.11+` minimum in `2.9.6`) or Pyodide.                            | High entity counts in Python gameplay logic hit interpreter overhead sooner than native Roc/Rust; `pyxel.flip()` on Web raises a recoverable `RuntimeError` (`3.0.6`) because browsers prohibit blocking main-thread loops. |
| **Toolchain Pinning**     | Builds track Rust nightly (`nightly-2026-11-19` in `3.0.3`) and Python `3.15.2` native wheels.                                              | Rebuilding from source on NixOS requires pinning matching nightly Rust + Emscripten/SDL2 versions.                                                                                                                          |

## 4. Concrete Relevance to ROC Arcade (`#28437`) & `id`

- **Headless Frame-Driven CI Pattern**: Pyxel `3.0.8`'s `headless=True` mode with identical frame loop + input injection is a direct blueprint for ROC Arcade's automated golden-frame and gameplay regression harness across all catalog titles.
- **Deterministic Procedural Chiptune (`blip_buf` + `rand_xoshiro` + MML)**: Embedding a lightweight Rust `blip_buf` + MML synth with seeded `gen_bgm` would give ROC Arcade games rich retro soundtracks in a few kilobytes without shipping megabytes of OGG/MP3 assets.
- **Software-Rendered Retro 3D (`Pyxel Cube`)**: Proves that low-poly software 3D feeding into a shared palette/dither/2D-clip framebuffer stays crisp, deterministic, and portable across Desktop, Wasm, and Android without complex GPU shader pipelines.

## 5. Primary Citations & Links

1. [kitao/pyxel GitHub Repository (`v3.0.8`, Dec 2026)](https://github.com/kitao/pyxel)
2. [kitao/pyxel CHANGELOG.md (`v2.5.0`–`v3.0.6`)](https://github.com/kitao/pyxel/blob/main/CHANGELOG.md)
3. [Pyxel `app2html` & Web Runtime Notes](https://ateliereclair.blog.fc2.com/blog-category-152.html)
