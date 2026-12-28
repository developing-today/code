# SFML `3.0.0` to `3.1.0` (2025–2026): C++17 Event Variants, `miniaudio`, HarfBuzz/SheenBidi Unicode 17.0 Shaping, TLS/SFTP Networking, QOI, and OpenGL/Wasm Limits vs. SDL3 `3.4` & Raylib `6.2`

- **Lane:** Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status:** Living Research Note (verified against official SFML 3.0/3.1 release notes and migration guides through December 2026)
- **Scope:** SFML `3.0.0`–`3.1.0` architecture (`system`, `window`, `graphics`, `audio`, `network`), C++17 API modernization, OpenAL-to-`miniaudio` audio migration, HarfBuzz + SheenBidi + `cpp-unicodelib` text shaping, Mbed TLS / `libssh2` / IPv6 / `sf::Dns` networking, QOI images, dependency footprint growth, OpenGL/Wasm/Android tradeoffs vs. SDL3 `3.4`, Raylib `6.2`, and Sokol for `ROC Arcade` (#28437).

## 1. Executive Summary

After roughly 12 years on the `2.x` line, **SFML 3** (`3.0.0`, followed by `3.0.2` on September 17, 2025, and **`3.1.0` on April 16, 2026**) modernized its five-module C++ multimedia toolkit (`system`, `window`, `graphics`, `audio`, `network`) around **C++17**, **`miniaudio`**, full **Unicode 17.0 / HarfBuzz / SheenBidi** text shaping, and **TLS/HTTPS/IPv6/SFTP** networking ([SFML Releases](https://github.com/SFML/SFML/releases); [Migration from SFML 3.0 to 3.1](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)).

For `ROC Arcade` (#28437), SFML `3.1.0` is an informative contrast to **SDL3 `3.4`**, **Raylib `6.2`**, and **Sokol**:

1. **Best-in-Class 2D Text Shaping Out of the Box:** Few lightweight C/C++ game toolkits ship HarfBuzz + SheenBidi + Unicode 17.0 BiDi/RTL/vertical shaping and per-glyph `GlyphPreProcessor` hooks directly in their core graphics module ([Migration from SFML 3.0 to 3.1](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)).
2. **Clean Audio Modernization (`miniaudio`):** Replacing legacy OpenAL with **`miniaudio`** (updated to `v0.11.24` on Linux in `3.1.0`) removes LGPL/system-OpenAL deployment friction and adds device sample-rate queries and stream rerouting ([SFML Releases](https://github.com/SFML/SFML/releases)).
3. **Decisive Disqualifiers as a Primary `ROC Arcade` Host:** SFML `3.1.0` remains **OpenGL / OpenGL ES only** (no native Vulkan/Metal/D3D12/WebGPU backend), lacks official first-class **WebAssembly / Emscripten** support, uses a C++17 object-oriented API (requiring C/FFI wrappers for Roc/Rust/Zig), and significantly expanded its FetchContent/system dependency tree in `3.1.0` (`HarfBuzz`, `SheenBidi`, `Mbed TLS`, `libssh2`).

## 2. Release Evolution (`3.0.0` → `3.0.2` → `3.1.0`, 2025–2026)

| Release     | Date          | Key Verified Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| :---------- | :------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`3.0.0`** | Early 2025    | Raised minimum standard to **C++17**; expanded test suite to `57%` code coverage; replaced **OpenAL** with **`miniaudio`**; `std::optional` + `sf::Event::getIf<T>()` / `sf::Event::visit()` / `handleEvents()` API; scoped `enum class`; strong `sf::Angle`; removed invalid-state default constructors; scissor & stencil testing ([SFML Releases](https://github.com/SFML/SFML/releases); [SFML 3.0 Migration Guide](https://www.sfml-dev.org/tutorials/3.0/getting-started/migrate/)).                                                                                                   |
| **`3.0.2`** | Sept 17, 2025 | C++20 build fixes (`#3394`), non-ASCII `sf::Image`/`sf::Font` path fixes (`#3403`, `#3422`), Android missing-resource crash fix (`#3476`), `sf::Packet` unsigned overflow fix (`#3441`), automated release builds ([SFML Releases](https://github.com/SFML/SFML/releases)).                                                                                                                                                                                                                                                                                                                  |
| **`3.1.0`** | Apr 16, 2026  | Revamped text engine (**HarfBuzz**, **SheenBidi**, **cpp-unicodelib**, **Unicode 17.0**); **TLS/HTTPS** (Mbed TLS), **SFTP** (`libssh2`, replacing `sf::Ftp`), **IPv6** & **`sf::Dns`**, callback-based `sf::SocketSelector` (`epoll`/`wepoll`); **QOI** image load/save; `sf::version()` runtime query; `std::string_view` in `sf::String`; optional fatal OpenGL errors; `miniaudio v0.11.24`; Android NPOT texture coordinate fix (`#3460`) ([SFML Releases](https://github.com/SFML/SFML/releases); [Migration 3.0 -> 3.1](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)). |

## 3. Architectural Highlights & Migration Pitfalls

### Type-Safe Event Handling & Zero-Copy Views

SFML `3.0` replaced C-style tagged unions (`sf::Event::type`) with `std::optional<sf::Event>` polling and typed `getIf<T>()` / `visit()` / `WindowBase::handleEvents()` visitors, while `3.1.0` added `std::string_view`, `std::wstring_view`, and `std::u32string_view` constructors on `sf::String` to avoid temporary `std::string` allocations ([SFML 3.0 Migration Guide](https://www.sfml-dev.org/tutorials/3.0/getting-started/migrate/); [Migration 3.0 -> 3.1](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)).

### Complex Text Shaping & Coordinate-Space Gotcha (`3.1.0`)

`3.1.0`'s HarfBuzz + SheenBidi + `cpp-unicodelib` stack supports pure RTL (Arabic/Hebrew), mixed BiDi, Devanagari/CJK shaping, ligatures, vertical orientation, dominant-script line alignment (`setLineAlignment()`), cluster grouping, and `GlyphPreProcessor` per-glyph styling. One subtle migration trap: **`getShapedGlyphs()` returns positions in local coordinates**, whereas the deprecated `findCharacterPos()` returned **global coordinates**—callers must apply the `sf::Text` transform explicitly ([Migration 3.0 -> 3.1](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)).

### Dependency Footprint Growth in `3.1.0`

Shipping modern text shaping and TLS/SFTP inside a multimedia library carries a real build/packaging cost. `3.1.0` added four compiled FetchContent/system dependencies (**HarfBuzz**, **SheenBidi**, **Mbed TLS**, **libssh2**) plus three header-only dependencies (**cpp-unicodelib**, **wepoll**, **qoi**) ([Migration 3.0 -> 3.1](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)). For Nix/CI hermetic builds, teams using only `sfml-graphics` should disable `sfml-network` to avoid pulling Mbed TLS and `libssh2`.

## 4. Comparison: SFML `3.1.0` vs. SDL3 `3.4`, Raylib `6.2`, and Sokol

| Dimension                  | SFML `3.1.0`                                                               | SDL3 `3.4`                                     | Raylib `6.2`                             | Sokol (`sokol_gfx`)                      |
| :------------------------- | :------------------------------------------------------------------------- | :--------------------------------------------- | :--------------------------------------- | :--------------------------------------- |
| **Language / FFI Surface** | C++17 OOP (separate C / .NET bindings)                                     | C99 ABI (direct Rust/Zig/Roc FFI)              | C99 ABI (direct Rust/Zig/Roc FFI)        | Single-header C99 (direct Zig/Rust/Wasm) |
| **Graphics Backend**       | OpenGL / OpenGL ES only                                                    | `SDL_GPU` (Vulkan, D3D12, Metal) + 2D renderer | OpenGL / GLES / WebGL + CPU image parity | Vulkan, Metal, D3D11, GLES3, WebGPU      |
| **Audio Backend**          | **`miniaudio`** (`v0.11.24`)                                               | Native OS backends + `SDL_mixer 3`             | `miniaudio`                              | `sokol_audio` (thin callback)            |
| **Text Shaping**           | **HarfBuzz + SheenBidi + Unicode 17.0** built in                           | Via `SDL_ttf` (HarfBuzz)                       | Basic bitmap/SDF font (external shaping) | External                                 |
| **WebAssembly / Android**  | Android/iOS improved in `3.1`; **no official first-class Emscripten/Wasm** | First-class Android + Emscripten/Wasm          | First-class Emscripten/Wasm + Android    | First-class WebGPU/WebGL2 Wasm + Android |
| **License**                | **zlib/png**                                                               | **zlib**                                       | **zlib/libpng**                          | **zlib/libpng**                          |

## 5. Concrete Relevance to `developing-today/code` (`ROC Arcade` #28437)

1. **Keep SDL3 `3.4` / Sokol / `wgpu` as Primary `ROC Arcade` Hosts:** Because `ROC Arcade` requires **WebAssembly browser delivery**, **Vulkan/Metal/WebGPU longevity** (especially on macOS where OpenGL is deprecated), and **clean C99 ABI boundaries** for Roc/Zig/Rust hosts, SFML `3.1.0` should **not** replace SDL3 or Sokol as our primary host shell.
2. **Borrow Two Concrete Design Wins for `ROC Arcade`:**
   - **QOI (Quite OK Image) Cartridge Sprite Option:** Like SFML `3.1.0`, supporting QOI alongside PNG gives lossless, ultra-fast decode with trivial code size for `ROC Arcade` cartridge assets.
   - **Type-Safe Event Variants & Local-Space Glyph Metrics:** Mirror SFML `3`'s exhaustive event-variant dispatch in Roc's host-guest event union, and keep text-shaping glyph positions strictly in **local coordinates** so transforms compose cleanly.

## 6. Related Catalog Articles (Verified Siblings)

- [SDL3 `3.4` (2026): `SDL_GPU` API, App Callbacks, Vulkan/D3D12/Metal, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [SDL3 `3.4`, `SDL_mixer 3`, `SDL_image 3.4`, and Raylib `6.2` Late-2026 Refresh](./sdl3-34-mixer-3-image-34-and-raylib-62-ros-audit-late-2026-refresh.md)
- [Raylib `6.2` (Oct 2026): CPU Image API Parity, CMake, and GPU Skinning](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)
- [`sokol_gfx` Vulkan Resource Views, `sokol-shdc`, and Zig/Rust Arcade Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
- [`wgpu` and `naga` (2025–2026): Pure-Rust WebGPU/Vulkan/Metal/DX12, MSRV `1.87`, and WGSL/SPIR-V Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- [`miniquad` Thin Wasm Bridge vs. `wgpu` and Sokol for `ROC Arcade` Host](./miniquad-thin-wasm-bridge-vs-wgpu-and-sokol-for-roc-arcade-host-2026.md)

## 7. Verified Primary Sources

1. [SFML Releases (`3.0.0`, `3.0.2`, `3.1.0` — April 16, 2026) — GitHub](https://github.com/SFML/SFML/releases)
2. [SFML 3.1 Official Migration Guide (3.0 -> 3.1: HarfBuzz, SheenBidi, Mbed TLS, `libssh2`, `sf::Dns`, QOI)](https://www.sfml-dev.org/tutorials/3.1/migration/sfml-3.0/)
3. [SFML 3.0 Official Migration Guide (C++17, `sf::Event`, Scoped Enums, `sf::Angle`)](https://www.sfml-dev.org/tutorials/3.0/getting-started/migrate/)
4. [SFML Official Changelog](https://www.sfml-dev.org/development/changelog/)
