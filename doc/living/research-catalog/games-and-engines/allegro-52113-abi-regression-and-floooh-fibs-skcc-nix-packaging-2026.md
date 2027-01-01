# Allegro 5.2.11.3 (ABI & Gamepad Refresh) and `floooh/fibs` + `skcc` Build-System Evaluation (2026)

- **Lane:** Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Tracking:** `Refs #20785`, `Refs #28437`
- **Status:** Researched (2027-01-01)
- **Next Refresh Due:** 2027-04-01
- **Batch:** `research-library-lane1-b234-v1`

## Summary

This article resolves two items queued by our [Wicked Engine `0.72.156` and Sokol Dec 2026 refresh](./wicked-engine-072156-dec-2026-and-sokol-dec-2026-dynamic-state-shdc-refresh-2026.md):

1. **Allegro `5.2.10.0` → `5.2.11.3` (Nov 2024 – Feb 9, 2026):** Stable zlib-licensed C multimedia library that moved Allegro 4 to its own repository, adopted OpenMPT as its default module audio handler, added an SDL controller DB-based gamepad subsystem and initial macOS OpenGL 3+ support in `5.2.11`, and then issued three rapid point fixes culminating in `5.2.11.3` to fix an ABI regression introduced in `5.2.11.0`.
2. **`floooh/fibs` (Floh's Infernal Build System) & `skcc` (Dec 2026):** TypeScript/Deno (`deno 2.6.x`, `jsr:@floooh/fibs@^1`) CMake wrapper replacing `fips` across `sokol-tools` and `sokol-samples`, evaluated specifically for Nix sandbox packaging friction and early signal on `floooh/skcc` (an experimental, explicitly "use at your own risk" shader compiler alternative to `sokol-shdc`).

## 1. Allegro `5.2.10.0` → `5.2.11.3`

### Architecture & Design Model

Allegro 5 ([liballeg.org](https://liballeg.org/), [Wikipedia](<https://en.wikipedia.org/wiki/Allegro_(software_library)>)) is an event-driven, hardware-accelerated C library (OpenGL / Direct3D backends) released under the **zlib license**, providing windows, input, bitmaps, primitives, fonts, audio recording/playback, video playback, and shader abstractions without imposing a game-engine scene graph. Since `5.2.0` (Apr 2016), Allegro maintains one `master` branch with source/ABI stability guarantees for stable APIs while gating experimental APIs behind `#define ALLEGRO_UNSTABLE`.

### Verified Release Timeline (2024–2026)

| Version               | Date         | Key Changes (Verified from [liballeg.org](https://liballeg.org/) & [GitHub Releases](https://github.com/liballeg/allegro5/releases))                                                                                                                                                                                                                                                   |
| --------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `5.2.10.0`            | Nov 27, 2024 | OpenMPT replaces DUMB as the default audio module handler in official binaries (DUMB temporarily retained); `keyboard_version` / `joystick_version` compatibility config options; `ALLEGRO_TRACE_LEVEL` env var; `al_get_display_adapter`, `al_get_render_state`, `al_android_open_fd`, and `al_ref_info`.                                                                             |
| `5.2.10.1`            | Dec 28, 2024 | Fixes macOS regressions and malformed source archives caused by missing `makeinfo` check in `5.2.10.0`.                                                                                                                                                                                                                                                                                |
| Repo Split            | Apr 20, 2025 | Allegro 4 branches, tags, and issues moved out of `liballeg/allegro5` into a separate repository; Allegro 4 remains explicitly "mostly abandoned."                                                                                                                                                                                                                                     |
| `5.2.11` (`5.2.11.0`) | Dec 24, 2025 | New joystick/gamepad system based on the community **SDL controller database**; initial **OpenGL 3+ support on macOS** (bitmap drawing works; primitives addon does not yet); fixed static linking, Japanese keyboard segfault, `LC_CTYPE=eo.ut8` X11 crash, and display-disconnect handling; removed native macOS image loader (`#1531`); packaging script now checks for `makeinfo`. |
| `5.2.11.1`            | Dec 29, 2025 | Fixes resize segfault and Windows linking regression (`#1691`) from `5.2.11`.                                                                                                                                                                                                                                                                                                          |
| `5.2.11.2`            | Jan 4, 2026  | Fixes further regressions from `5.2.11` and `5.2.11.1`.                                                                                                                                                                                                                                                                                                                                |
| `5.2.11.3`            | Feb 9, 2026  | **Fixes an ABI regression introduced in `5.2.11.0`.**                                                                                                                                                                                                                                                                                                                                  |

### Trade-offs & Cross-Platform / Wasm / Android Implications

- **ABI Discipline Lesson:** Even mature libraries promising `5.2.x` ABI stability can ship accidental breaks when introducing a major subsystem (like the `5.2.11.0` SDL controller DB gamepad layer). Three patch releases in 47 days (`5.2.11.1`–`5.2.11.3`) underscore why `developing-today/code` should pin exact minor/patch revisions in Nix and run ABI symbol checks across host DLL/shared-library updates.
- **macOS OpenGL 3+ Is Partial:** Bitmap rendering works on macOS OpenGL 3+, but the primitives addon does not yet support it. For modern desktop/mobile rendering, [SDL3 `3.4`](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md) (`SDL_GPU` over Vulkan/D3D12/Metal) and [Sokol](./sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md) remain stronger foundations.
- **WebAssembly / Emscripten:** Allegro runs in browsers via Emscripten on top of SDL (the project has shipped runnable Emscripten examples since `5.2.7`/`5.2.8`). That indirection works for legacy C ports, but adds layer overhead compared to [raylib `6.2`](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md) or Sokol/WebGPU.
- **Android:** Supported upstream, with `al_android_open_fd` added in `5.2.10` for Android file-descriptor interoperability.
- **Comparison Snapshot:**

| Library                                                                                                                                                              | License | Modern GPU RHI                    | Wasm Path            | Role vs. ROC Arcade (`#28437`)                                                          |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- | --------------------------------- | -------------------- | --------------------------------------------------------------------------------------- |
| **Allegro `5.2.11.3`**                                                                                                                                               | zlib    | OpenGL / D3D (macOS GL3+ partial) | Emscripten (via SDL) | Reference for legacy C ports, `ALLEGRO_UNSTABLE` API gating, and ABI-pinning discipline |
| **[SDL3 `3.4`](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)**                                                    | zlib    | `SDL_GPU` (Vulkan/D3D12/Metal)    | Emscripten           | Preferred native host shell                                                             |
| **[raylib `6.2`](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)**                                                                         | zlib    | rlgl (OpenGL/GLES)                | Emscripten           | Rapid C prototyping & examples                                                          |
| **[SFML `3.1.0`](./sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md)** | zlib    | OpenGL                            | Limited              | Modern C++17 alternative                                                                |

## 2. `floooh/fibs` (Floh's Infernal Build System) & `skcc`

### Architecture (`floooh/fibs`)

`floooh/fibs` ([GitHub](https://github.com/floooh/fibs), MIT license) is a **TypeScript/Deno-based CMake wrapper and task runner**, positioned as the spiritual successor to `fips`. Build scripts are written in TypeScript importing `jsr:@floooh/fibs@^1` and run via Deno `2.6.x` with CMake `3.x` and optional Ninja `1.9.x+`.

Key architectural properties verified from [floooh/fibs](https://github.com/floooh/fibs), [sokol-tools](https://github.com/floooh/sokol-tools), and [sokol-samples](https://github.com/floooh/sokol-samples):

- **Non-intrusive dependency management:** Imports third-party C/C++ repos directly from git rather than git submodules; local dev overrides use `./fibs link <name> <path>`.
- **Extensible target platforms via Deno:** WASI, Emscripten, Android, and IDE integrations live in regular dependencies rather than requiring PRs to `fibs` core.
- **Built-in SDK installers:** Commands such as `./fibs emsdk install`, `./fibs android install`, and `./fibs skcc install` manage toolchains and compilers imperatively.
- **Generated CMake:** Generates `CMakeLists.txt` (with a noted TODO in [fibs#1](https://github.com/floooh/fibs/issues/1) to mark generated files clearly and handle `--parallel` memory pressure on ARM Macs).

### Nix Packaging Friction Assessment

For reproducible Nix CI builds of `sokol-shdc` (and any ROC Arcade host tooling using `sokol-tools`), `fibs` introduces four concrete friction points compared to plain CMake:

1. **Deno `2.6.x` + JSR network dependency:** `jsr:@floooh/fibs@^1` resolves over the network at configure time unless vendored or pre-cached in a fixed-output derivation (FOD).
2. **Dynamic git imports inside `fibs`:** Git-based dependency fetching breaks offline Nix sandboxes; Nix derivations must either pass pre-fetched `fetchFromGitHub` sources via `./fibs link` / patched imports or bypass `fibs` entirely using the underlying CMake graph (or `sokol-tools`'s `./build_docker.sh` Alpine reference as a recipe check).
3. **Imperative SDK installers:** `./fibs emsdk install` and `./fibs android install` mutate `.fibs/sdks/` at runtime and cannot run inside pure Nix builds; Nix should inject `pkgs.emscripten` / Android SDK via CMake toolchain flags instead.
4. **Static Linux linking default:** `sokol-tools` notes `./fibs build` produces a statically linked Linux executable by default, which is helpful for distributing `sokol-shdc` binaries once built cleanly in Nix (or via musl/stdenv).

**Recommendation (verified constraint + engineering judgment):** For Nix packaging of `sokol-shdc`, prefer invoking CMake directly against pinned `fetchFromGitHub` inputs (or vendoring the Deno/JSR lockfile only if upstream removes raw CMake support). Do not run `./fibs emsdk install` or `./fibs android install` inside CI derivations.

### Early Signal: `floooh/skcc` (Dec 2026)

`sokol-samples` documents an optional experimental shader compiler flag: `./fibs skcc install` followed by `./fibs set shdc skcc`. On Dec 13, 2026, Andre Weissflog (`@flohofwoe.bsky.social`, [Bluesky post](https://bsky.app/profile/flohofwoe.bsky.social/post/3n4lbjwjfms2o)) explicitly characterized `github.com/floooh/skcc` as an experimental, vibe-coded ("use at your own risk") WIP shader compiler alongside `sokol-shadertoy`. **Do not adopt `skcc` for ROC Arcade production builds yet**; keep `sokol-shdc` as the pinned compiler and queue `skcc` for a check-in once it leaves WIP status.

## 3. Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`) ABI Policy:** Adopt Allegro's `#define ALLEGRO_UNSTABLE` pattern for experimental host/cartridge APIs while keeping stable C ABI symbols pinned and regression-tested across patch releases.
- **Nix Build Hygiene (`sokol-shdc`):** Keep `sokol-shdc` builds strictly offline in Nix by overriding `fibs`'s dynamic git/JSR fetches with pinned inputs.
- **Cross-Platform Host Selection:** Confirms our existing hierarchy—SDL3 `3.4` and Sokol remain the primary host candidates over Allegro `5.2.11.3` for WebGPU/modern-GPU + Wasm targets.

## 4. Newly Queued Follow-Ups

1. **`github.com/floooh/skcc` & `sokol-shadertoy`:** Re-check maturity and SPIR-V/WGSL/MSL parity once `skcc` exits WIP status.
2. **Allegro 4 standalone repository:** Optional archival check if any retro C game ports in the catalog still depend on Allegro 4.4.x.
3. **Wicked Engine Linux SDL2 vs. SDL3 CMake flag check:** Still pending from `b233` (upstream README snippet did not expose exact CMake toggle names via search).

## Primary Sources & Cross-Links

- Allegro official site (`5.2.11.3`, Feb 9, 2026; Allegro 4 split Apr 20, 2025): https://liballeg.org/
- Allegro 5 GitHub Releases (`5.2.10`–`5.2.11.1`): https://github.com/liballeg/allegro5/releases
- Allegro software library overview (zlib license, Emscripten/SDL): https://en.wikipedia.org/wiki/Allegro_(software_library)
- `floooh/fibs` repository: https://github.com/floooh/fibs
- `floooh/fibs` design & TODO tracker (`#1`): https://github.com/floooh/fibs/issues/1
- `floooh/sokol-tools` README (`deno 2.6.x`, `./fibs build`, static Linux binary): https://github.com/floooh/sokol-tools
- `floooh/sokol-samples` README (`fibs` workflows, `skcc` opt-in): https://github.com/floooh/sokol-samples
- `@flohofwoe.bsky.social` on `floooh/skcc` (Dec 13, 2026): https://bsky.app/profile/flohofwoe.bsky.social/post/3n4lbjwjfms2o
- Related catalog entries:
  - [wicked-engine-072156-dec-2026-and-sokol-dec-2026-dynamic-state-shdc-refresh-2026.md](./wicked-engine-072156-dec-2026-and-sokol-dec-2026-dynamic-state-shdc-refresh-2026.md)
  - [sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md](./sokol-shdc-oct-2026-fragment-storage-buffers-fibs-and-webgpu-bindings-2026.md)
  - [sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
  - [raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md](./raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026.md)
  - [sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md](./sfml-30-to-310-2025-2026-cpp17-events-miniaudio-harfbuzz-sheenbidi-tls-qoi-and-opengl-wasm-limits-vs-sdl3-and-raylib-62-for-roc-arcade-2026.md)
