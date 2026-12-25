# raylib 6.2 (Oct 15, 2026): CPU `Image` / GPU `Texture` API Parity, Modular `config.h` & GPU Skinning

- **Slug**: `raylib-62-oct-2026-cpu-image-api-parity-cmake-and-gpu-skinning-2026`
- **Category**: C Game Libraries, Software/GPU Renderer Parity & Arcade Host Tooling
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [raylib 6.2 CPU/GPU Parity & Modular Build Strip for ROC Arcade Starter](./raylib-62-cpu-gpu-parity-and-modular-build-for-roc-arcade-starter.md)
  - [raylib 5.5 to 6.0 CPU Software Renderer, Platform Memory & CLI Config (2026)](./raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md)
  - [raylib 6.0 Platform Memory & Headless Golden-Frame Testing](./raylib-60-platform-memory-headless-golden-frame-testing.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Released on **October 15, 2026** (commit `0256645`), **raylib `6.2`** began as a CMake build-system patch following raylib `6.0` (April 23, 2026) and grew into a substantive **+500-commit**, **+300-change** release closing ~100 issues (total +2,240), adding **+20 API functions** (total **619**), **+10 examples** (total **225**), and **+100 contributors** (total **+950**) ([raysan5/raylib Releases](https://github.com/raysan5/raylib/releases), [raylib CHANGELOG](https://github.com/raysan5/raylib/blob/master/CHANGELOG)). Its headline architectural change is a **full redesign of the CPU `Image` drawing API to mirror the GPU `Texture`/Screen drawing API with matching function semantics and parameter order**—enabling clean software-vs-GPU rendering equivalence without bespoke translation layers.

## 2. Release Progression (`5.5` → `6.0` → `6.2`)

| Release          | Date         | Scale & Headline Changes                                                                                                                                                                                                                       | Relevance to ROC Arcade (`#28437`)                                                                   |
| ---------------- | ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| **raylib `5.5`** | Nov 18, 2024 | 580 API functions; batching normals, clipboard image reading, CRC32/MD5/SHA1 helpers                                                                                                                                                           | Baseline stable C99 API                                                                              |
| **raylib `6.0`** | Apr 23, 2026 | 600 API functions (+2,000 commits); redesigned `Model`/`ModelSkeleton`/`ModelAnimation` with optimized **GPU skinning**; redesigned **`config.h`** allowing CLI feature stripping (`-DSUPPORT_FILEFORMAT_OBJ=0`, disabling `rmodels`/`raudio`) | Lets Nix/Zig/C hosts strip unused 3D/audio decoders cleanly at compile time for tiny arcade runtimes |
| **raylib `6.2`** | Oct 15, 2026 | **619 API functions** (+500 commits); **CPU `Image` drawing API aligned 1:1 with GPU Screen/`Texture` drawing API** (matching parameter order across `rshapes`, `DrawPixel()`, etc.); CMake fixes                                              | Directly unlocks deterministic CPU headless golden-frame testing alongside GPU presentation          |

## 3. Trade-Offs, Failure Modes & Cross-Platform Implications

- **API Surface Creep vs. Modular Stripping**: Reaching 619 exported C functions increases binding maintenance for Rust/Zig/Roc FFI hosts, making raylib `6.0+`'s redesigned `config.h` CLI toggles (`-DSUPPORT_*=0`) essential to keep Wasm and embedded arcade binary footprints small.
- **CPU-vs-GPU Rasterization Drift**: Even with 1:1 parameter parity between CPU `Image` and GPU `Texture` draw calls, sub-pixel rasterization and floating-point blending differences between software and OpenGL/WebGL/GLES3 backends mean golden-frame CI tests should compare CPU-to-CPU reference captures or enforce a bounded per-pixel tolerance when validating GPU output.
- **C ABI Ergonomics**: Pure C99 structs with zero hidden C++ runtime dependencies remain ideal for Roc/Zig/Rust FFI hosts across Linux, macOS, Windows, Android, and Emscripten/Wasm.

## 4. Concrete Relevance to `developing-today/code`

- **ROC Arcade (`#28437`) Host Reference**: A raylib `6.2` host compiled with `-DSUPPORT_*=0` flags can render identical 2D arcade draw lists either to an in-memory CPU `Image` (for headless CI replay/screenshot diffs) or to the GPU screen (for desktop/Wasm play) using the same parameter order.

## 5. Primary Citations

- [raysan5/raylib Releases (`v6.2` Oct 15, 2026; `v6.0` Apr 2026; `v5.5` Nov 2024)](https://github.com/raysan5/raylib/releases)
- [raysan5/raylib CHANGELOG](https://github.com/raysan5/raylib/blob/master/CHANGELOG)
