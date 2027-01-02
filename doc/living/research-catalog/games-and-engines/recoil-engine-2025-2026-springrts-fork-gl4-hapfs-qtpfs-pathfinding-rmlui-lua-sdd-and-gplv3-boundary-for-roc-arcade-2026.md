# Recoil Engine (`beyond-all-reason/RecoilEngine`, 2025–2026): SpringRTS Fork, GL4 Renderer, HAPFS/QTPFS Multi-Threaded Pathfinding, RmlUi, Lua 5.1 `.sdd` Packaging, and GPLv3 Boundary for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines
- **Tracking**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Last Verified**: 2027-01-02
- **Primary Sources**:
  - [beyond-all-reason/RecoilEngine (GitHub)](https://github.com/beyond-all-reason/RecoilEngine)
  - [RecoilEngine Issue Labels & Architecture Subsystems](https://github.com/beyond-all-reason/RecoilEngine/labels)
  - [beyond-all-reason/Beyond-All-Reason (GitHub)](https://github.com/beyond-all-reason/Beyond-All-Reason)
  - [Recoil 2026.09.02 Release Microblog (Nov 16, 2026)](https://www.beyondallreason.info/microblogs/214)
  - [BAR Engine Update Microblog (Apr 16, 2025)](https://www.beyondallreason.info/microblogs/149)
  - [Beyond All Reason — Wikipedia](https://en.wikipedia.org/wiki/Beyond_All_Reason)
  - [RecoilEngine vs Beyond-All-Reason — LibHunt](https://www.libhunt.com/compare-RecoilEngine-vs-Beyond-All-Reason)
  - [RTSGameBench: An RTS Benchmark for Strategic Reasoning by Vision-Language Models (Jun 2026)](https://www.researchgate.net/publication/407240848_RTSGameBench_An_RTS_Benchmark_for_Strategic_Reasoning_by_Vision-Language_Models)

## Executive Summary

**Recoil Engine** ([beyond-all-reason/RecoilEngine](https://github.com/beyond-all-reason/RecoilEngine), **756 stars, 360 forks**, **GPLv3 or later**) is the actively maintained fork and continuation of the **SpringRTS `105.0`** real-time strategy engine. It powers **Beyond All Reason** ([beyond-all-reason/Beyond-All-Reason](https://github.com/beyond-all-reason/Beyond-All-Reason), **4.4k stars, 727 forks**), a Total Annihilation / Supreme Commander-inspired epic-scale RTS whose developers signed a **Steam publishing deal with Hooded Horse in June 2026**, as well as sister titles like **Zero-K**.

Across its 2025–2026 CalVer releases (`2025.03` → `2026.07.04` → **`2026.09.02`** in November 2026 → nightly CI **`2026.11.13`** in December 2026), Recoil Engine has evolved well beyond legacy SpringRTS with a **modern OpenGL 4 (GL4) renderer**, **multi-threaded HAPFS and QTPFS pathfinding**, an integrated **RmlUi** (HTML/CSS + SVG) UI layer, **SDL** input handling, and reproducible **Docker (`docker-build-v2/`)** builds. For **ROC Arcade (`#28437`)**, Recoil Engine is **not** a candidate embeddable runtime (due to its GPLv3 license, heavyweight desktop OpenGL 4 C++ footprint, and lack of Wasm/Android targets), but it provides four high-value architectural lessons: **strict lockstep pathfinding determinism**, **`.sdd` hot-override mod/cartridge packaging**, **headless Lua unit testing + static linting gates**, and **VLM/AI agent benchmarking** (via June 2026's `RTSGameBench`).

## Architecture & Core Subsystems

Per the [RecoilEngine repository](https://github.com/beyond-all-reason/RecoilEngine) and [subsystem taxonomy](https://github.com/beyond-all-reason/RecoilEngine/labels), the engine separates core C++ simulation and rendering from Lua-scripted game rules and UI:

| Subsystem                  | Verified Implementation & Role                                                                                                                                                                                                    |
| :------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Rendering Pipeline**     | Modern **GL4 (OpenGL 4)** renderer with GPU-side terrain normals/shading, SSAA-aware minimap + 90° minimap rotation, skybox rotation, and **Custom Explosion Generators (CEG)** particle/VFX system.                              |
| **Pathfinding**            | Dual multi-threaded pathfinders: **HAPFS** (Hybrid A* Pathfinding) and **QTPFS** (Quadtree Pathfinding), tuned for large-scale RTS unit counts and deterministic lockstep simulation.                                             |
| **UI Framework**           | **RmlUi** (HTML/CSS-based UI framework) with **SVG vector graphics support** (added in the 2025–2026 cycle) alongside legacy Lua UI widgets and a dedicated **Keybind Editor** supporting modifier keys and widget keybinds.      |
| **Scripting & Game Logic** | **Lua 5.1** API exposing engine bindings to game mods, widgets, and gadgets (`recoil-lua-library` submodule, `modinfo.lua`), paired with **Busted** unit tests and **EmmyLua** type checking via **Lux** (`lx test`, `lx check`). |
| **Input & Platform Layer** | **SDL** input layer (keyboard, mouse, controller) on **Windows** and **Linux** (`amd64-linux.7z`, Flatpak), with an active **macOS** port push (`MacOS` issue label).                                                             |
| **Packaging & Tooling**    | **`.sdd`** directory-based live development archives (`devmode.txt` override), **`pr-downloader`** auxiliary asset/archive tool, and **`docker-build-v2/`** CMake/Docker reproducible engine builds.                              |

## 2025–2026 Release Highlights & Evolution

- **April 2025 (`2025.03` / `changelog-2025-03`)**: Moved terrain normals and shading updates to the GPU, added SVG support to the RmlUi framework, shipped SSAA crisper minimaps and 90° minimap/skybox rotation, improved HAPFS obstacle navigation, cut QTPFS memory usage, sped up archive checksumming, fixed HyperThreading CPU affinity, and resolved freezes when cancelling thousands of queued factory units.
- **June 2026 (Commercial & Research Milestones)**: Beyond All Reason signed a Steam publishing deal with **Hooded Horse**, and researchers published **RTSGameBench** (`Jun 2026`), using Recoil Engine as a testbed for Vision-Language Model (VLM) strategic reasoning.
- **August–December 2026 (`2026-07-04` → `2026.09.02` → nightly `2026.11.13`)**: Focused on simulation stability and developer-facing fixes—resolving **pathfinding-induced lockstep desyncs**, shallow-water ship pathing stalls around underwater structures, terrain-occluded weapon muzzle line-of-fire bugs, neutral-target attack-queue stalls, **Linux/Wayland disappearing cursor** bugs, `/unbind` keybind prefix collisions, and audio input reconnect loops.

## Failure Modes, Licensing & Cross-Platform Trade-Offs

1. **Multi-Threaded Pathfinding Desync Risk**: Even in a mature lockstep engine, multi-threaded pathfinding (`HAPFS`/`QTPFS`) remains a recurring source of multiplayer desyncs (`Fixed desyncs related to pathfinding` in `2026.09.02`). Any parallelized navigation step in a lockstep simulation requires strict deterministic tie-breaking and CI replay verification.
2. **GPLv3 License Boundary**: Recoil Engine is licensed under **GPLv3 or later**, preventing static or direct linkage into permissively licensed or proprietary hosts without full GPLv3 compliance.
3. **Desktop-Only OpenGL 4 Footprint (No Wasm/Android)**: Recoil targets desktop **Windows and Linux** (with macOS in progress) over OpenGL 4; it does **not** target WebAssembly, WebGPU, or Android mobile GPUs, making it unsuitable for ROC Arcade's browser/Android cartridge runtime.
4. **Contributor Scaling & Automated Lint Gates**: In 2026, Beyond All Reason introduced automated non-LLM formatting and static analysis checks (and an explicit AI usage policy in `RecoilEngine`) specifically to absorb high volumes of AI-assisted PRs without overwhelming core reviewers.

## Concrete Lessons for ROC Arcade (`#28437`)

1. **Adopt `.sdd`-Style Unpacked Directory Cartridges for Local Dev**: Recoil's pattern of letting a local directory ending in `.sdd` (gated by a `devmode.txt` flag) seamlessly override packaged game archives (`modinfo.lua`) is an ergonomic blueprint for ROC Arcade cartridge hot-iteration alongside packed release archives.
2. **Separate Simulation Determinism from UI/VFX & Test in Headless CI**: Pairing a typed Lua/script test runner (`EmmyLua` + `Busted`) with nightly engine-pinned mission tests (`ci: bump nightly test missions to engine 2026.11.13`) directly mirrors what ROC Arcade needs to catch lockstep or physics regressions across host updates.
3. **Prefer `RmlUi`-Style Declarative Vector/CSS UI or `egui` for Complex Overlays**: Recoil's migration toward **RmlUi + SVG** confirms that vector-scalable declarative HUDs age far better than pixel-baked UIs across HiDPI and 4K displays.
4. **Use Deterministic Headless Replays for Agent Benchmarking**: Just as **RTSGameBench** leverages Recoil for VLM evaluation, ROC Arcade's deterministic fixed-timestep host can serve as a clean, reproducible reinforcement-learning and VLM agent benchmark harness.

## Related Catalog Entries

- [OpenRA (2026 Playtests): .NET 10, ARM64, Fixed-Point Lockstep, MiniYAML Traits, Replays, and GPLv3 Boundary](./openra-2026-playtests-dotnet10-arm64-fixed-point-lockstep-miniyaml-traits-replays-and-gplv3-boundary-for-roc-arcade-2026.md)
- [OpenRCT2 v0.5.0 to v0.5.8 (Dec 2026): QuickJS-NG No-JIT Plugin Sandbox, Lockstep Desyncs, Android, and OpenTTD 15](./openrct2-v050-to-v058-dec-2026-quickjs-ng-no-jit-plugin-sandbox-lockstep-desyncs-android-and-openttd-15-for-roc-arcade-2026.md)
- [OpenTTD 15.0 to 16.0 (Dec 2026): NewGRF Bytecode Badges, Squirrel Opcode Sandbox, Lockstep Desync Replay, and BaNaNaS](./openttd-150-to-160-dec-2026-newgrf-bytecode-badges-squirrel-opcode-sandbox-lockstep-desync-replay-and-bananas-for-roc-arcade-2026.md)
- [Easel (Dec 2026): 100% Incremental Rollback Netcode, Exponential Flattening, Audio Slip, and Language-Level Determinism vs. GGRS](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
- [Rerecast, Polyanya 0.18, and Recast Navigation (2025–2026): Pure-Rust `no_std` Deterministic Navmesh, Bevy 0.20, Avian, and Flowfields](./rerecast-polyanya-018-and-recast-navigation-2025-2026-pure-rust-no-std-deterministic-navmesh-bevy-020-avian-and-flowfields-for-roc-arcade-2026.md)
- [Headless CLI and MCP Agent Game Authoring for ROC Arcade (Starter)](./headless-cli-and-mcp-agent-game-authoring-for-roc-arcade-starter.md)
