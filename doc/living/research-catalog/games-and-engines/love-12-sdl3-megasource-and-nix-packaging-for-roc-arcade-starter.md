# LÖVE 12 SDL3 `megasource` & Nix Packaging for ROC Arcade

- **Slug**: `love-12-sdl3-megasource-and-nix-packaging-for-roc-arcade-starter`
- **Category**: SDL3 Native Host & Linux Packaging
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Items**:
  - [LÖVE 12.0 SDL3 (3.4.10) Migration, megasource CMake Bundling & Linux AppImage Packaging (2026)](./love-12-sdl3-3410-migration-megasource-cmake-and-linux-packaging-2026.md)
  - [LÖVE 12.0 Milestone (2025–2026): Vulkan/Metal, Compute Shaders & HiDPI Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
  - [SDL3 3.2 to 3.4: SDL_gpu, Vulkan/D3D12/Metal & Android JNI Pinning (2026)](./sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026.md)
  - [SDL3 GPU vs. wgpu for ROC Arcade Host Shell](./sdl3-gpu-vs-wgpu-for-roc-arcade-host-shell.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

LÖVE `12.0`'s mandatory jump from SDL2 to **SDL3** (`3.4.10` in `love2d/megasource`, while Nixpkgs tracks `sdl3` `3.4.20`–`3.4.22` as of late December 2026) exposes every sharp edge of cross-platform native 2D host distribution: Linux distro package lag, transitive `pkg-config` propagation (`Requires.private`), runtime `dlopen` Vulkan/Wayland loader dependencies, and Windows/macOS superbuild drift ([Building LÖVE Wiki](https://love2d.org/wiki/Building_L%C3%96VE), [`love2d/megasource`](https://github.com/love2d/megasource), [NixOS/nixpkgs#324694](https://github.com/NixOS/nixpkgs/issues/324694), [nixpkgs-update queue](https://nixpkgs-update-logs.nixos.org/~supervisor/queue.html)). Rather than replicating LÖVE's CMake `megasource` superbuild inside `developing-today/code`, ROC Arcade (`#28437`) should pin **SDL3 `>= 3.4.10`** in the Nix flake (cached in our Cloudflare Nix binary cache), explicitly propagate `vulkan-loader` and Wayland/X11 runtime libraries, and publish self-contained Linux AppImage/tarball artifacts for non-Nix desktops.

## 2. History & Evolution of Hermetic SDL3 Packaging

1. **SDL2 Era (`LÖVE 11.x`)**: Every major Linux distribution shipped stable `libsdl2-dev` packages, so Linux builds dynamically linked system SDL2 while Windows/macOS relied on tagged `love2d/megasource` snapshots built with Visual Studio 2013+ ([`love2d/megasource`](https://github.com/love2d/megasource)).
2. **SDL3 Transition (2024–2026)**: Upstream SDL3 introduced `SDL_gpu` (Vulkan/Metal/D3D12) and tightened `sdl3.pc` by listing transitive dependencies (such as `alsa` and `x11`) in `Requires.private` ([libsdl-org/SDL#11112](https://github.com/libsdl-org/SDL/issues/11112)). On NixOS, `sdl3` landed via `NixOS/nixpkgs#326699` (Jan 2025) and immediately required follow-up PR `#375829` to add `vulkan-loader` to `dlopenPropagatedBuildInputs` so `SDL_CreateGPUDevice()` would not fail at runtime ([NixOS/nixpkgs#324694](https://github.com/NixOS/nixpkgs/issues/324694)).
3. **Late-2026 Convergence**: By mid-2026, `love2d/megasource` pinned SDL3 `3.4.10` with CMake `>= 3.1` and Visual Studio 2019+, while upstream LÖVE explicitly directed Linux packagers to `love-appimage-source` because LTS Linux distros still lack current SDL3 packages ([Building LÖVE Wiki](https://love2d.org/wiki/Building_L%C3%96VE)). By December 2026, Nixpkgs `sdl3` reached `3.4.20`–`3.4.22` ([nixpkgs-update queue](https://nixpkgs-update-logs.nixos.org/~supervisor/queue.html)).

## 3. Architecture & Packaging Strategy Comparison

| Dimension                 | LÖVE 12 `megasource` (CMake Superbuild)        | Linux `love-appimage-source`                         | Nix Flake + Cloudflare Binary Cache (ROC Arcade Target)                                                                    |
| :------------------------ | :--------------------------------------------- | :--------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------- |
| **Primary Targets**       | Windows (VS 2019+ / NSIS `PACKAGE`), macOS     | End-user Linux desktops (LTS distros)                | Linux/macOS devShells, CI, NixOS hosts, cross-build inputs                                                                 |
| **SDL3 Pinning**          | Vendored C/C++ tree (`3.4.10`+) in `libs/love` | Bundled `libSDL3.so` inside AppDir                   | Flake `nixpkgs` lock (`sdl3 >= 3.4.20`) with deterministic hash                                                            |
| **Runtime `dlopen` Risk** | Low (DLLs/dylibs shipped beside binary)        | Medium (must exclude glibc/GPU drivers, bundle SDL3) | Must keep `vulkan-loader`, Wayland, and X11 in `dlopenPropagatedBuildInputs` / `LD_LIBRARY_PATH`                           |
| **`pkg-config` Handling** | Bypassed via CMake targets                     | Self-contained AppImage build container              | Propagated `.pc` inputs satisfy `sdl3.pc` `Requires.private` ([SDL#11112](https://github.com/libsdl-org/SDL/issues/11112)) |
| **CI Rebuild Cost**       | Recompiles C/C++ deps per cache miss           | Containerized AppImage build per release             | Near-zero via Cloudflare Nix binary cache substitution                                                                     |

## 4. Mechanics, Trade-Offs & Failure Modes

### 4.1 Verified Failure Modes in Nix + SDL3 Hosts

- **Missing `dlopen` Vulkan Loader**: `SDL_CreateGPUDevice()` loads Vulkan via `dlopen` rather than direct `DT_NEEDED` linkage. Omitting `vulkan-loader` from `dlopenPropagatedBuildInputs` (or wrapper `LD_LIBRARY_PATH`) causes clean compilation followed by silent GPU initialization failure ([NixOS/nixpkgs#324694](https://github.com/NixOS/nixpkgs/issues/324694)).
- **Wayland vs. X11 Video Driver Fallback**: Building SDL3 in a stripped sandbox without Wayland headers or runtime client libraries yields `SDL_Init(SDL_INIT_VIDEO)` failures (`No available video device` / `wayland not available`) on Wayland compositors ([NixOS/nixpkgs#324694](https://github.com/NixOS/nixpkgs/issues/324694)).
- **`sdl3.pc` `Requires.private` Breakage**: Unlike SDL2, SDL3's generated `sdl3.pc` lists underlying backend `.pc` modules in `Requires.private`, causing `pkg-config --cflags sdl3` or `PKG_CHECK_MODULES([SDL3], [sdl3])` to fail unless transitive `.pc` files are propagated into `PKG_CONFIG_PATH` ([libsdl-org/SDL#11112](https://github.com/libsdl-org/SDL/issues/11112)).
- **Linux Distro ABI Lag**: Dynamically linking system `libSDL3.so` fails on Ubuntu/Debian LTS machines that only ship SDL2; AppImage or self-contained tarball bundling is mandatory for public Linux release artifacts ([Building LÖVE Wiki](https://love2d.org/wiki/Building_L%C3%96VE)).

### 4.2 Benchmarks, Binary Footprint & Cross-Platform Implications

- **Desktop vs. Wasm32 & Android**: Native SDL3 desktop hosts (Linux/macOS/Windows) benefit directly from Nix pinning (`sdl3 >= 3.4.10`) plus AppImage/zip release packaging. Browser targets (`Launchpad` / Web) bypass SDL3 entirely via Canvas/WebGL2/WebGPU + Wasm, while Android native hosts must pin SDL3 Java/JNI glue (`org.libsdl.app`) in lockstep with the native `.so` ABI and 16 KB page alignment ([SDL3 3.2–3.4 Android JNI Pinning](./sdl3-32-to-34-sdl-gpu-vulkan-d3d12-metal-and-android-jni-pinning-2026.md)).
- **Build-Time vs. Runtime Footprint**: Nix binary caching amortizes SDL3 + CMake compilation across all developers and CI runners, avoiding the multi-minute per-runner superbuild cost of `megasource` while still allowing a thin release step that wraps the Nix-built binary into an AppImage for non-Nix Linux users.

## 5. Epistemic Classification

- **Verified Facts**: LÖVE 12 requires SDL3, `love2d/megasource` updated to SDL3 `3.4.10` (CMake `>= 3.1`, VS 2019+, NSIS `PACKAGE`), upstream recommends `love-appimage-source` on Linux due to distro SDL3 lag ([Building LÖVE Wiki](https://love2d.org/wiki/Building_L%C3%96VE), [`love2d/megasource`](https://github.com/love2d/megasource)); `NixOS/nixpkgs#324694` documented `vulkan-loader` in `dlopenPropagatedBuildInputs` (`#375829`) and Wayland video init failures; `libsdl-org/SDL#11112` documented `sdl3.pc` `Requires.private` propagation; Nixpkgs `sdl3` tracks `3.4.20`–`3.4.22` in Dec 2026 ([nixpkgs-update queue](https://nixpkgs-update-logs.nixos.org/~supervisor/queue.html)).
- **Vendor / Maintainer Claims**: Upstream LÖVE maintainers characterize `love-appimage-source` as the preferred path for broad Linux distribution until distro SDL3 adoption matures.
- **Speculation / Forward Design**: Shipping a single Nix-built Linux AppImage wrapper for ROC Arcade native hosts should eliminate distro SDL3 drift without maintaining a separate CMake superbuild, pending end-to-end validation on non-Nix Ubuntu LTS and SteamOS test images.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and Fleet

- **ROC Arcade (`#28437`) & Roc**: Pin `sdl3` (`>= 3.4.10`, tracking Nixpkgs `3.4.20+`) in the root Nix flake for the native ROC Arcade host shell, assert `vulkan-loader` and Wayland/X11 runtime propagation in `devShell` checks, and emit a bundled Linux AppImage alongside macOS/Windows native builds.
- **`id` & `Launchpad`**: Keep web/Wasm cartridges decoupled from SDL3 so `Launchpad` browser sessions remain zero-install, while native desktop `id` shells share the Nix-pinned SDL3/wgpu runtime.
- **`Super` & `Fleet`**: Populate the Cloudflare Nix binary cache with the pinned `sdl3` derivation and native host closure so `Fleet` CI workers and contributor workstations never rebuild SDL3 from source.

## 7. Primary Citations

- [Building LÖVE — LÖVE Wiki](https://love2d.org/wiki/Building_L%C3%96VE)
- [`love2d/megasource` — CMake Superbuild Repository (GitHub)](https://github.com/love2d/megasource)
- [NixOS/nixpkgs#324694 — Package request: libSDL3 & `dlopenPropagatedBuildInputs` Vulkan fix](https://github.com/NixOS/nixpkgs/issues/324694)
- [libsdl-org/SDL#11112 — `pkg-config` `Requires.private` changes between SDL2 and SDL3](https://github.com/libsdl-org/SDL/issues/11112)
- [NixOS `nixpkgs-update` Queue (`sdl3` 3.4.20 → 3.4.22, Dec 2026)](https://nixpkgs-update-logs.nixos.org/~supervisor/queue.html)
