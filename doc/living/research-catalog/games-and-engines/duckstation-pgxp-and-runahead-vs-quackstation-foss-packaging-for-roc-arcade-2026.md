# DuckStation PGXP & Runahead vs. QuackStation FOSS Packaging for ROC Arcade

- **Slug**: `duckstation-pgxp-runahead-vs-quackstation-starter`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r2` (promoted primary-source synthesis)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [DuckStation (2024–Dec 2026) Deep Dive](./duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
  - [mGBA Savestate-in-PNG & Lua/GDB Harness for ROC Arcade](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)

## 1. Executive Summary

The 2024–2026 divergence between **DuckStation** (upstream, re-licensed under **CC BY-NC-ND**) and **QuackStation** (the hard fork of DuckStation's final September 2024 **GPLv3** release) illustrates a decisive architectural and legal trade-off for retro hosts, Nix flakes, and the 298-game **ROC Arcade** platform. Upstream DuckStation continues to ship major rendering and latency breakthroughs—including **PGXP** (sub-pixel geometry/texture/depth precision), **Rasterizer Order Views (ROV) / Fragment Shader Interlock (FSI)** accurate blending, multi-arch JITs (`x86-64`, `ARMv7`, `AArch64`, `RISC-V/RV64`), and late-2026 **rewind/runahead storage refactoring** (`71b03e846`) plus PGXP+runahead crash fixes (`34b31b4d2`)—but its non-FOSS license blocks derivative packaging and distro redistribution ([DuckStation on Emulation King](https://emulationking.com/sony/ps1/emulator/duckstation/), [DuckStation Source Overview](https://github.com/themartiancompany/duckstation)).

**QuackStation** (`cameronbosch/quackstation`) preserves OSI-approved GPLv3 redistributability for Flathub, Nixpkgs, and Linux distributions, but forfeits two years of upstream GPU/PGXP/runahead engineering and must maintain its own Qt/dependency stack ([`cameronbosch/quackstation`](https://github.com/cameronbosch/quackstation)). For ROC Arcade, the technical lesson is to design a **unified, renderer-decoupled deterministic snapshot ring buffer** that powers 1–2 frame runahead and rewind without GPU-cache corruption, while enforcing a strict **OSI-license gate** on every host and cartridge dependency.

## 2. Architecture, History & Evolution

### 2.1 DuckStation's Technical Architecture (2019–Dec 2026)

Created by Connor McLaughlin (`stenzek`), DuckStation targets high PlayStation 1 accuracy while running smoothly on modest hardware across Windows (`x64`/`ARM64`), Linux (AppImage/Flatpak), macOS (`11.0+` Universal), and Android (`ARMv7`/`AArch64`/`x86_64`) ([DuckStation Source Overview](https://github.com/themartiancompany/duckstation), [DuckStation — Emulation General Wiki](https://emulation.gametechwiki.com/index.php/DuckStation)):

- **Multi-architecture JIT & rendering backends**: Dynamic recompilers for `x86-64`, `ARMv7/AArch32`, `AArch64`, and `RISC-V/RV64` paired with software and hardware renderers (`D3D11`, `D3D12`, `OpenGL`, `Vulkan`, `Metal`), true 24-bit color upscaling, and ROV/FSI accurate semi-transparency blending.
- **PGXP (Parallel/Precision Geometry Transform Pipeline)**: Intercepts fixed-point integer PS1 vertex transforms to retain high-precision floating-point coordinates, eliminating affine texture warping and polygon jitter.
- **Runahead & Rewind Engine (Late-2026 Refactor)**: December 2026 upstream commits refactored rewind and runahead snapshot storage (`71b03e846`) and fixed a crash when toggling PGXP while runahead was active (`34b31b4d2`), alongside Lanczos ringing reduction (`0e5df74ed`) and edge-directed display scaling (`3fdebf60d`) ([DuckStation on Emulation King](https://emulationking.com/sony/ps1/emulator/duckstation/)).

### 2.2 The License Split & QuackStation Hard Fork

In September 2024, upstream DuckStation transitioned to **CC BY-NC-ND** (Creative Commons Attribution-NonCommercial-NoDerivatives), making it source-available rather than OSI-approved Free and Open Source Software ([DuckStation on Emulation King](https://emulationking.com/sony/ps1/emulator/duckstation/)). Because `NC-ND` forbids commercial redistribution and derivative patches, Linux distributions, Flathub packagers, and NixOS maintainers cannot legally patch or redistribute modified builds. **QuackStation** forked from the final pre-September-2024 GPLv3 commit to preserve an independent, redistributable codebase—retaining the Qt + Dear ImGui UI and core hardware/JIT backends while explicitly disclaiming affiliation with DuckStation trademarks ([`cameronbosch/quackstation`](https://github.com/cameronbosch/quackstation)).

## 3. Comparative Matrix: DuckStation vs. QuackStation vs. ROC Arcade Target

| Dimension                        | DuckStation (Dec 2026 Upstream)                                                       | QuackStation (GPLv3 Fork)                        | ROC Arcade Host Target                                                               |
| -------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------ |
| **License & Redistributability** | CC BY-NC-ND (source-available, non-FOSS)                                              | GPLv3 (OSI-approved FOSS)                        | Strict OSI-only (MIT / Apache-2.0 / BSD)                                             |
| **Snapshot / Runahead Storage**  | Refactored rewind/runahead storage (`71b03e846`), PGXP toggle bug fixed (`34b31b4d2`) | Pre-Sep-2024 snapshot stack                      | Unified slab/ring-buffer snapshot allocator shared by runahead, rewind, and rollback |
| **Renderer Cache Coupling**      | PGXP vertex cache must stay coherent across state loads                               | Older PGXP/GPU pipeline                          | Pure simulation `State` strictly separated from host GPU caches                      |
| **Packaging (Nix / Flathub)**    | Blocked from derivative distro packaging; official AppImage/Play Store only           | Packaging-friendly via CMake + Ninja + Clang/LLD | Reproducible Nix flake + content-hashed Wasm32 + Android APK                         |

## 4. Mechanics, Failure Modes & ROC Arcade Engineering

### 4.1 Why PGXP + Runahead Crashed—and How ROC Arcade Prevents It

Runahead eliminates internal game-loop input latency by saving state on frame $N$, injecting current player input, silently stepping $K$ frames (`1–2` frames) with audio/video suppressed, presenting frame $N+K$, and rolling back to frame $N$ on the next real tick.

In emulators like DuckStation, **PGXP maintains side-band high-precision vertex caches** parallel to emulated PS1 RAM. Toggling PGXP mid-runahead caused desynchronization between serialized CPU/RAM state and live GPU/PGXP cache structures (fixed in `34b31b4d2`).

ROC Arcade avoids this entire failure class by construction:

1. **Zero side-band renderer state in gameplay**: Every Roc cartridge's `tick : State, Input -> (State, List DrawCmd)` emits an immutable frame command list (`List DrawCmd`). The host renderer is a stateless consumer of `DrawCmd`—so rolling back `State` for runahead or rewind never leaves stale GPU/PGXP caches behind.
2. **Pre-allocated ring-buffer snapshot pool**: Both 1–2 frame runahead and 10–30 second rewind share one fixed-capacity arena of serialized `State` buffers (zero per-frame heap fragmentation). During silent runahead ticks, the host discards `List DrawCmd` and audio samples, executing only the pure `tick` transition.
3. **Deterministic PNG-embedded savestates**: Pairing the same compact snapshot binary with PNG metadata chunks (as detailed in [mGBA Savestate-in-PNG & Lua/GDB Harness](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)) lets CI and players share reproducible bug-report screenshots that double as loadable savestates.

### 4.2 Cross-Platform, Wasm & Android Implications

- **Desktop (Linux/macOS/Windows)**: Native host runs 1–2 frame runahead effortlessly within a `< 1 ms` per-tick budget for 2D arcade games.
- **Wasm/Browser**: Browser `<canvas>` / WebGPU pipelines already add 1–2 frames of compositor latency; optional 1-frame runahead inside the Wasm cartridge compensates for browser compositor lag while keeping memory bounded inside a single Wasm linear-memory ring buffer.
- **Android**: Touch/Bluetooth gamepad latency makes 1-frame runahead valuable on 60–120 Hz mobile displays, provided thermal throttling disables runahead automatically if frame time exceeds `50%` of the frame budget.

## 5. Evidence Classification

- **Verified Facts**:
  - DuckStation is licensed under CC BY-NC-ND, ships builds for Windows (`x64`/`ARM64`), Linux (AppImage), macOS, and Android, supports PGXP, ROV/FSI blending, multi-arch JITs (`x86-64`, `ARMv7`, `AArch64`, `RV64`), and shipped December 2026 commits refactoring rewind/runahead storage (`71b03e846`) and fixing a PGXP+runahead toggle crash (`34b31b4d2`) ([DuckStation on Emulation King](https://emulationking.com/sony/ps1/emulator/duckstation/), [DuckStation Source Overview](https://github.com/themartiancompany/duckstation)).
  - QuackStation (`cameronbosch/quackstation`) is an independent hard fork of DuckStation's final pre-September-2024 FOSS release retaining Qt + Dear ImGui frontends and CMake/Ninja/Clang builds ([`cameronbosch/quackstation`](https://github.com/cameronbosch/quackstation)).
- **Vendor / Upstream Claims**:
  - DuckStation documentation states its default configuration is designed to run all playable PS1 games accurately on modest hardware ("a CPU faster than a potato" with OpenGL 3.1 / Vulkan 1.0+ GPU) ([DuckStation Source Overview](https://github.com/themartiancompany/duckstation), [Emulation General Wiki](https://emulation.gametechwiki.com/index.php/DuckStation)).
- **Speculation / Open Engineering Questions**:
  - Exact frame-time overhead of 2-frame runahead on complex 2D physics titles in ROC Arcade's Wasm32 host on low-end Android devices needs empirical profiling once the shared snapshot ring buffer is implemented.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Roc` / ROC Arcade (`doc/roc-arcade-program/`)**: Validates keeping simulation `State` 100% pure and renderer-decoupled so 1–2 frame runahead, rewind, and deterministic replay share one compact snapshot ring buffer without GPU-cache desync bugs.
- **`Launchpad`**: Strict OSI-license enforcement (automated via `cargo-deny` / Nix license checks) ensures Launchpad's web and desktop distribution never hits a CC-BY-NC-ND packaging cliff.
- **`Fleet`**: Reproducible Nix builds and CI license gates protect `Fleet` build artifacts and mirror caches from non-redistributable upstream license flips.
- **`id` & `Super`**: The ring-buffer snapshot + stateless-render pattern applies directly to undo/redo and time-travel debugging in `Super` canvas/editor sessions.

## 7. Primary Citations & Cross-Links

- [`cameronbosch/quackstation` — GitHub](https://github.com/cameronbosch/quackstation)
- [DuckStation Source & Feature Overview — GitHub Mirror](https://github.com/themartiancompany/duckstation)
- [DuckStation Releases, License & Dec 2026 Commits — Emulation King](https://emulationking.com/sony/ps1/emulator/duckstation/)
- [DuckStation — Emulation General Wiki](https://emulation.gametechwiki.com/index.php/DuckStation)
- Related catalog entries:
  - [DuckStation (2024–Dec 2026) Deep Dive](./duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
  - [mGBA Savestate-in-PNG & Lua/GDB Harness for ROC Arcade](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)
