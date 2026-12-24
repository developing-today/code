# LÖVE 12.0 SDL3 (3.4.10) Migration, megasource CMake Bundling & Linux AppImage Packaging (2026)

- **Slug**: `love-12-sdl3-3410-migration-megasource-cmake-and-linux-packaging-2026`
- **Category**: 2D Arcade Frameworks, SDL3 Adoption & Cross-Platform Native Packaging
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [LÖVE 12 SDL3 megasource & Nix Packaging for ROC Arcade Starter](./love-12-sdl3-megasource-and-nix-packaging-for-roc-arcade-starter.md)
  - [LÖVE 12.0 Milestone (2025–2026): Vulkan/Metal, Compute Shaders & HiDPI Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
  - [SDL3 3.2 to 3.4: SDL_gpu, Vulkan/D3D12/Metal & Android JNI Pinning (2026)](./sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

As **LÖVE `12.0`** progressed through 2026, its full migration from **SDL2 to SDL3** (updating `love2d/megasource` to **SDL3 `3.4.10`** in mid-2026) reshaped how 2D Lua arcade games are built and distributed across Windows, macOS, and Linux ([Building LÖVE Wiki](https://love2d.org/wiki/Building_L%C3%96VE), [love2d/megasource](https://github.com/love2d/megasource), [LÖVE 12 System Requirements Thread](https://love2d.org/forums/viewtopic.php?t=96869)). Because many mainstream Linux distributions still lag behind on system **SDL3** packages, upstream LÖVE explicitly recommends **`love-appimage-source`** for Linux builds while maintaining **`megasource`** (CMake + Visual Studio 2019+/2022) as the canonical hermetic dependency tree on Windows and macOS.

## 2. Build & Packaging Architecture (`LÖVE 12` vs. `LÖVE 11`)

| Dimension                 | LÖVE `11.x` (Legacy)                    | LÖVE `12.0` (2026)                                                                                                                                                     |
| ------------------------- | --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Platform Layer**        | SDL2 (widely packaged in Linux distros) | **SDL3** (`megasource` updated to **SDL3 `3.4.10`**) ([megasource](https://github.com/love2d/megasource), [Building LÖVE](https://love2d.org/wiki/Building_L%C3%96VE)) |
| **Windows Toolchain**     | Visual Studio 2013+                     | **Visual Studio 2019+** (CMake `>= 3.1`, NSIS for installer via `PACKAGE` target) ([megasource](https://github.com/love2d/megasource))                                 |
| **Linux Packaging**       | Distro system packages (`apt`/`dnf`)    | Upstream recommends **`love-appimage-source`** because many Linux distros do not yet ship SDL3 ([Building LÖVE](https://love2d.org/wiki/Building_L%C3%96VE))           |
| **Dependency Versioning** | Tagged `megasource` per release         | Matching `megasource` branch/tag builds all C/C++ deps in one tree (`libs/love` drop-in)                                                                               |

## 3. Trade-Offs & Failure Modes

- **Linux Distro SDL3 Lag**: Relying on host distro packages for SDL3 breaks builds on older LTS Linux distributions; self-contained AppImage (or Nix flake pinning SDL3 `3.4.x`) is mandatory for reproducible desktop builds ([Building LÖVE](https://love2d.org/wiki/Building_L%C3%96VE)).
- **Hermetic `megasource` vs. Nix**: `megasource` solves Windows/macOS C/C++ dependency drift cleanly, whereas on Linux/NixOS our existing Nix flake + Cloudflare Nix binary cache achieves the same hermeticity for ROC Arcade's SDL3/wgpu native host without maintaining a parallel CMake superbuild.

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437` & Nix)

- **Pin SDL3 `>= 3.4.10` in Nix & Bundle for Linux Releases**: Any ROC Arcade native host using SDL3 (or prototyping in LÖVE 12) should pin SDL3 `>= 3.4.10` in Nix and ship self-contained Linux artifacts (AppImage or static/bundled runtime) rather than assuming distro SDL3 availability.

## 5. Verification & Epistemic Notes

- **Verified Facts**: LÖVE 12's hard requirement on SDL3 instead of SDL2, upstream recommendation to use `love-appimage-source` on Linux due to distro SDL3 gaps, `love2d/megasource` updating SDL3 to `3.4.10`, Visual Studio 2019+ requirement for LÖVE 12+ (vs. VS 2013 for LÖVE 11), CMake `>= 3.1`, NSIS `PACKAGE` target, and `libs/love` superbuild workflow are verified directly from `love2d.org` and `github.com/love2d/megasource`.
