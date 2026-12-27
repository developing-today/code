# `pygame-ce` `2.5.3`–`2.5.9` (2025–2026) & `3.0` SDL3 Migration: `pygbag`/Pyodide Wasm, `sse2neon` Windows ARM64 SIMD, PyPI Trusted Provenance & `LGPL-2.1` Boundary vs. SDL3, Raylib 6.2 & SFML 3.1 for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Captured**: 2026-12-27
- **Primary Programs**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, `id`, `launchpad`, Nix/Cloudflare packaging
- **Status**: Living Research Reference (`Refs #20785`, `Refs #28437`)

## Executive Summary

**`pygame-ce` (Pygame — Community Edition)** is the actively maintained fork of upstream `pygame` led by former core developers under a democratic governance model. While legacy upstream `pygame` stalled at `2.6.1` (Sep 29, 2024, with binary wheels stopping at CPython `3.13`), `pygame-ce` shipped seven production releases across 2025–2026 culminating in **`2.5.9` on Dec 23, 2026**—supporting **CPython `3.11`–`3.15` and PyPy `3.11`** with **41 release artifacts carrying full PyPI Trusted Publishing provenance attestations** ([pygame-ce GitHub Releases](https://github.com/pygame-community/pygame-ce/releases), [pygame-ce on PyPI](https://pypi.org/project/pygame-ce/)).

Four engineering developments across `2.5.3`–`2.5.9` and the in-flight `3.0.0` milestone make `pygame-ce` a sharp architectural case study for `developing-today/code` and ROC Arcade:

1. **Multi-release SDL3 (`3.0.0`) migration & the `SDL3_mixer` compatibility shim**: With `55/95` issues closed in Milestone #8 ([3.0.0 Milestone](https://github.com/pygame-community/pygame-ce/milestone/8)), core modules (`Surface`, `display`, `Window`, `font`, `image`, `joystick`, `camera`, `scrap`, `transform`, `draw`, `mask`) now compile and run against SDL3, while audio became the primary migration bottleneck because `SDL3_mixer` diverges fundamentally from `SDL2_mixer`—leading maintainers to build internal `_audio` and `_sdl3_mixer` emulation layers (#3581, #3657, #3753, #3814).
2. **Native Windows on ARM64 + `sse2neon` parallel SIMD**: `2.5.7` (Mar 2, 2026) introduced native `win_arm64` wheels and macOS `universal2` wheels (#2505, #3625), and `2.5.8` (Aug 9, 2026) integrated **`sse2neon`** (#3761) so ARM64 blitting, transforms, and scaling no longer trailed emulated `x86_64`.
3. **Emscripten WebAssembly (`pygbag` + Pyodide/PyScript) via Meson**: `2.5.6` (Oct 19, 2025) restored browser Wasm support with Python `3.13` Emscripten builds (#3496) and Meson `buildconfig` support for **`pygbag` and Pyodide/PyScript** (#3588), though Briefcase explicitly marked web builds incompatible in `2.5.8` (#3817).
4. **`LGPL-2.1-or-later` license & wheel-size boundary**: `pygame-ce` ships `9.2–17.0 MB` platform wheels bundling SDL2 (`>= 2.26.5`), `SDL2_mixer`, `SDL2_image`, `SDL2_ttf`, plus embedded `SDL_rotozoom` and `SDL_gfx` under `LGPL-2.1-or-later`—fine for dynamic desktop/prototyping usage, but heavier and legally stricter for static single-binary Wasm/mobile cartridges than zlib-licensed **SDL3**, **Raylib 6.2**, **SFML 3.1**, or **LÖVE 12**.

## 1. Release Trajectory & Governance Split (`2.5.3`–`2.5.9`, 2025–2026)

| Release | Date       | Python & Runtime Matrix                                  | Headline Technical Changes                                                                                                                                                                                                                                                                                   |
| ------- | ---------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `2.5.3` | 2025-02-09 | Drops Python `3.8`; SDL2 `>= 2.0.14`                     | `Window(utility=True)` (#3226); `Rect.move_ip` +19% / `collidepoint` +17% (#3214); color parsing `>2x` faster (#3297/#3302); stub-driven docs (`#3188`); `dev.py` replacing `setup.py` workflows (#3128)                                                                                                     |
| `2.5.4` | 2025-06-01 | SDL2 `2.32.6`, `SDL2_image 2.8.8`, `SDL2_mixer 2.8.1`    | `image.load_animation` for GIF/WebP (#3372); `_sdl2.video` / `Renderer` port from Cython to C (#3317/#3327); GIL status in `print_debug_info` (#3355); WebP asset minification                                                                                                                               |
| `2.5.5` | 2025-06-07 | Adds Python `3.14` + PyPy `3.11` wheels (retroactive)    | Fixes palettized `transform` regression (#3464) and macOS Briefcase notarization failure caused by non-ASCII tutorial filenames (#3478); multiphase init for `surface` (#3354)                                                                                                                               |
| `2.5.6` | 2025-10-19 | Python `3.9`–`3.14` + PyPy `3.11`; SDL `2.32.10`         | Lazy `surfarray`/`sndarray` halves import time (`200 ms` -> `100 ms`, #3249); Emscripten `pygbag` + Pyodide Meson support (#3496/#3588); `Texture` C port (#3330); `draw.flood_fill` (#2840); `transform.pixelate` (#2354); `Vector` +30% (#3458); `(F)Rect.inflate` +25–30% via `FASTCALL` (#3518)          |
| `2.5.7` | 2026-03-02 | Python `3.10`–`3.14` (drops `3.9`)                       | macOS `universal2` wheels (#3625); native **Windows on ARM64** wheels (#2505); `Font.outline` (#3597); mouse `clicks` property (#3712); NixOS `Surface` SDL-idiomatic fixes (#3639)                                                                                                                          |
| `2.5.8` | 2026-08-09 | Python `3.10`–`3.15` (#3900)                             | **`sse2neon` SIMD on Windows ARM64** (#3761); `_audio` and `_sdl3_mixer` SDL3 shims (#3657/#3753/#3814); `Window.handle` (#3219); C unit testing (#3477); GCC 16 `-Werror` fixes (#3784); Briefcase web marked incompatible (#3817)                                                                          |
| `2.5.9` | 2026-12-23 | Python `3.11`–`3.15` + PyPy `3.11` (drops `3.10`, #4009) | Maintenance & security hardening ahead of `3.0`: segfault fixes in huge-surface draw (#3967), `Mask.convolve` (#4016), Linux zero-length `Sound` crash (#4037), `Renderer.from_window` ref leak (#3887); updated SDL2/Brotli/libtiff/freetype; **41/41 artifacts with PyPI Trusted Publishing attestations** |

**Fork detection contract**: Both `pygame` and `pygame-ce` claim the `pygame` import namespace (users must `pip uninstall pygame` before installing `pygame-ce`). Code relying on `pygame-ce`-only APIs such as `FRect` / `get_frect()` or `image.load_animation()` should guard with `getattr(pygame, "IS_CE", False)`.

## 2. Architecture, Performance & Failure Modes

### 2.1 C Extension Core, SIMD & Startup Latency

`pygame-ce` exposes a Pythonic imperative 2D API over a C/Cython extension layer wrapping SDL2 (and experimentally SDL3). Two notable 2025–2026 architectural shifts directly improve performance and maintainability:

- **Eliminating Cython & eager NumPy imports**: Porting `_sdl2.video`, `Renderer`, and `Texture` from Cython to pure C (#3317, #3327, #3330) reduced build friction and tightened refcounting, while lazy-loading `surfarray` and `sndarray` (#3249) avoided importing NumPy at startup—cutting cold `import pygame` latency from **`200 ms` to `100 ms`** in maintainer benchmarks.
- **Hot-path C micro-optimizations & `sse2neon`**: Switching `(F)Rect.inflate(_ip)` to `FASTCALL` yielded **25–30% faster** calls (#3518), tuple-based `Vector` construction sped up **up to 30%** (#3458), and porting SSE2 blitting/transform intrinsics via **`sse2neon`** on Windows ARM64 (#3761) closed a severe regression where native `2.5.7` ARM64 builds ran slower than emulated `x86_64` on pixel-heavy workloads.

### 2.2 Failure Modes & Operational Gotchas

- **`SDL3_mixer` breaking redesign**: Unlike `SDL3`'s straightforward surface/event renames, `SDL3_mixer` replaces the legacy channel/chunk model with a track-and-audio-graph architecture. `pygame-ce` must maintain `_sdl3_mixer` emulation (#3581, #3657) to preserve backwards compatibility for `pygame.mixer`, illustrating why audio APIs are the hardest surface to bridge across SDL major versions.
- **Thread safety & GIL transition**: `pygame.Window` is not thread-safe (explicitly warned in `2.5.9` via #3888), and while `2.5.4`–`2.5.6` added GIL/free-threaded diagnostic indicators (#3355, #3554), CPython free-threaded (`3.13t`–`3.15t`) wheels are not yet shipped in the `2.5.9` release matrix.
- **Float array rounding trap**: `surfarray.blit_array` and `surfarray.make_surface` silently round float NumPy arrays (#3844), creating subtle performance and precision traps in procedural pixel-buffer workflows.
- **Emscripten / `pygbag` constraints**: Browser execution requires an `async def main()` loop yielding via `await asyncio.sleep(0)` on every frame so Emscripten yields to the browser event loop, and ships the full CPython-Wasm + SDL2 runtime (~tens of megabytes compressed) compared to sub-100 KB native Wasm cartridges (e.g., LittleJS `29 KB` or WASM-4 `64 KB`).
- **Package collision & notarization pitfalls**: Installing both `pygame` and `pygame-ce` in the same virtual environment corrupts the `pygame` namespace; non-ASCII bundled filenames previously broke macOS Briefcase notarization (#3478).

## 3. Comparative Matrix: `pygame-ce` vs. SDL3, Raylib 6.2, SFML 3.1 & LÖVE 12

| Dimension               | `pygame-ce` `2.5.9` (`3.0` dev)                                 | SDL3 (`3.2`–`3.4`)                           | Raylib `6.2`                                    | SFML `3.1.0`                   | LÖVE `12` (SDL3)                         |
| ----------------------- | --------------------------------------------------------------- | -------------------------------------------- | ----------------------------------------------- | ------------------------------ | ---------------------------------------- |
| Primary Language        | Python (`3.11`–`3.15`, PyPy `3.11`) + C core                    | C (universal FFI/ABI)                        | C99 (universal FFI/ABI)                         | C++17                          | LuaJIT / Lua + C++                       |
| Graphics Backend        | SDL2 2D software `Surface` + `_sdl2` `Renderer` (SDL3 in `3.0`) | `SDL_GPU` (Vulkan/D3D12/Metal) + 2D Renderer | OpenGL / software CPU renderer (`Image` parity) | OpenGL / OpenGL ES             | SDL3 + OpenGL/Metal/Vulkan               |
| Audio Stack             | `SDL2_mixer` (`_sdl3_mixer` shim for `3.0`)                     | `SDL3_mixer` (track graph)                   | `miniaudio`                                     | `miniaudio`                    | OpenAL Soft                              |
| Wasm / Web Path         | Emscripten via `pygbag` / Pyodide (heavy CPython runtime)       | Native Emscripten (`SDL_GPU`/WebGL2)         | Native Emscripten (lightweight)                 | Limited (OpenGL/Wasm friction) | `love.js` (Emscripten)                   |
| Android & Mobile        | Community/Briefcase gaps (no official PyPI Android wheels)      | First-class (`JNI` + `SDL_App` callbacks)    | First-class NDK                                 | NDK supported                  | First-class Android APK                  |
| Supply-Chain Provenance | **Full PyPI Trusted Publishing attestations** (`41/41` files)   | Signed GitHub releases                       | GitHub releases                                 | GitHub releases                | GitHub releases                          |
| License                 | **`LGPL-2.1-or-later`**                                         | **zlib**                                     | **zlib**                                        | **zlib**                       | **zlib**                                 |
| Role for ROC Arcade     | Rapid 2D prototyping & headless dummy-driver fixture scripts    | Primary low-level host shell candidate       | Reference C host & CPU golden-frame testing     | C++17 reference comparison     | Lua scripting & megasource Nix reference |

## 4. Concrete Relevance to ROC Arcade (`#28437`), `doc/roc-arcade-program/` & `developing-today/code`

1. **Keep ROC Arcade's production host on zlib-licensed native/Wasm stacks (SDL3 / `wgpu` / Raylib), NOT `pygame-ce`**: Python's interpreter footprint, `pygbag` Wasm payload overhead, lack of first-class Android wheels, and `LGPL-2.1` static-linking obligations rule out `pygame-ce` as a shipping ROC Arcade runtime or cartridge host.
2. **Adopt four high-signal engineering patterns from `pygame-ce` `2.5.x`–`3.0`**:
   - **Headless dummy-driver PNG regression harness**: `pygame-ce` validates rendering and movement in CI using `SDL_VIDEODRIVER=dummy` + deterministic frame counts + PNG capture—a lightweight pattern we can mirror for ROC Arcade's headless golden-frame verification (`doc/roc-arcade-program/`).
   - **Audio ABI decoupling before SDL3 adoption**: `pygame-ce`'s `SDL3_mixer` bottleneck (#3581) reinforces keeping ROC Arcade's host audio ABI minimal and track/buffer-oriented (closer to `SDL3_mixer` / `miniaudio`) rather than exposing legacy channel-slot semantics.
   - **Single-source type-stub documentation**: `pygame-ce`'s migration of reference docs into `.pyi` stubs (#3188, #3296, #3389) so IDEs and web docs never drift maps cleanly to generating ROC Arcade host-ABI docs directly from Roc interface modules.
   - **Release attestation gating**: `pygame-ce 2.5.9`'s `41/41` Trusted Publishing provenance attestations on PyPI provide a concrete supply-chain baseline alongside our immutable provenance gate for Nix/Cloudflare R2 binary artifacts.
3. **Scoped Prototyping Utility**: For fast weekend arcade prototypes, AI-assisted game-loop experiments, or contributor onboarding scripts that generate tilemaps/test fixtures before porting logic to Roc, `pygame-ce >= 2.5.9` (installed via `uv` or Nix `pkgs.python3Packages.pygame-ce`) is strictly preferable to legacy `pygame 2.6.1`.

## 5. Cross-Links in `doc/living/research-catalog/games-and-engines/`

- [SDL3 3.4 (2026): `SDL_GPU` API, App Callbacks, Vulkan/D3D12/Metal & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [SDL3_mixer 3.2.6: Audio Graph, Tracks & Memory-Buffer Mixing (2026)](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)
- [Raylib 6.2 (Oct 2026): CPU Image API Parity, CMake & GPU Skinning](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)
- [SFML 3.0–3.1.0 (2025–2026): C++17 Events, `miniaudio`, HarfBuzz/SheenBidi, TLS, QOI & OpenGL/Wasm Limits vs. SDL3 & Raylib 6.2](./sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md)
- [LÖVE 12: SDL3 3.4.10 Migration, Megasource CMake & Linux Packaging (2026)](./love-12-sdl3-3410-migration-megasource-cmake-and-linux-packaging-2026.md)
- [LittleJS (2025–2026): Zero-Dependency 2D/3D HTML5 Engine, 29 KB Tree-Shaken Bundles & Single-File Arcade](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)

## 6. Primary Sources

1. `pygame-community/pygame-ce`, _[GitHub Releases (`2.5.3`–`2.5.9`, Feb 2025 – Dec 23, 2026)](https://github.com/pygame-community/pygame-ce/releases)_.
2. PyPI, _[pygame-ce `2.5.9` Project Metadata, Wheel Matrix, `LGPL-2.1-or-later` License & Trusted Publishing Attestations](https://pypi.org/project/pygame-ce/)_ (verified Dec 24, 2026).
3. `pygame-community/pygame-ce`, _[Milestone #8: `3.0.0` (SDL3 Migration & API Changes)](https://github.com/pygame-community/pygame-ce/milestone/8)_ and _[Issue #2331: SDL3 -> pygame-ce 3.0?](https://github.com/pygame-community/pygame-ce/issues/2331)_.
4. `pygame-community/pygame-ce`, _[Repository & Source](https://github.com/pygame-community/pygame-ce)_.
