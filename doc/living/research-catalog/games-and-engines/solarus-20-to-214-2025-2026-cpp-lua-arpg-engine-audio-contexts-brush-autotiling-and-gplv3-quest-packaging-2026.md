# Solarus 2.0 to 2.1.4 (2025–2026): C++/Lua Action-RPG Engine, Audio Contexts, Brush Auto-Tiling & GPLv3 Quest Packaging

> **Status**: Living Research Reference (`Lane 1 — Games & Engines`)
> **Verified**: 2026-12-24
> **Primary Targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, `super/`, `store/`, `player/` (2D action-adventure cartridge packaging, audio DSP contexts, auto-tiling pipelines, and license-boundary auditing)
> **Related Catalog Entries**:
> - [SDL3 Mixer 3.2.6 Audio Graph, Tracks & Memory-Buffer Mixing (2026)](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)
> - [Tiled and LDtk 2D Level Pipelines for ROC Arcade (2026)](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)
> - [ROC Arcade Tilemap Schema & Hot-Reload Starter](./roc-arcade-tilemap-schema-and-hot-reload-starter.md)
> - [ScummVM 2026 CalVer (2026.1–2026.4), MetaEngine, OSystem & Multi-Engine Preservation](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
> - [LÖVE 12.0 Milestone (2025–2026): Vulkan/Metal, Compute Shaders & Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)

## Executive Summary

[Solarus](https://www.solarus-games.org/) is a mature, GPLv3-licensed 2D action-RPG engine written in C++ with a Lua scripting API (LuaJIT by default, with vanilla Lua 5.1 selectable via CMake) that reached its **20th anniversary** with **Solarus 2.1.0** on **July 27, 2026**—marking `13,961` commits, `33` releases, and `1,412` resolved tickets (`579` bugs fixed)—and stabilized through **Solarus 2.1.4** on **October 27, 2026** ([Solarus 2.1.0 announcement](https://www.solarus-games.org/news/2026-07-27-new-release-2-1-0-20-year-anniversary/); [GitLab v2.1.4 release](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4)).

Across the **2.0.0** (April 1, 2025) through **2.1.4** (October 27, 2026) cycle, Solarus evolved beyond its origins as a *Zelda: Mystery of Solarus* C++ remake into a multi-game launcher and authoring suite supporting local multiplayer, a modernized gamepad API, three scoped **Audio Contexts** (`main`, `game`, `map`) with built-in DSP effects (echo, reverb, high-pass/low-pass filters, flanger, chorus), a **Brush** auto-tiling tool in Solarus Quest Editor, and commercial Steam releases such as Max Mraz's Souls-like *Tombwater* ([Solarus 2025 retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/); [Solarus 2.0.0 release](https://www.solarus-games.org/news/2025-04-01-solarus-2-0-0-release/)).

For `developing-today/code` and the **ROC Arcade Program**, Solarus is **not** a drop-in runtime dependency because its **GPL v3** engine license conflicts with permissive MIT/Apache-2.0 host shells and it lacks a first-class WebAssembly/browser target. However, its `.solarus` / `.zip` quest archive contract, multi-version backward compatibility (`1.5`, `1.6`, `2.0`, `2.1`), scoped audio-context DSP model, and unified Launcher + Editor split provide concrete architectural patterns we can adopt directly in `super/`, `store/`, and `id-audio-mml` / `id-sprites`.

## 1. Architecture & Runtime Stack

Solarus separates its headless/runtime core from its desktop authoring and launcher tooling ([Solarus compilation guide](https://github.com/capsterx/solarus/blob/release-1.6.4/compilation.md); [Libregamewiki Solarus](https://libregamewiki.org/Solarus)):

| Layer | Component / Dependency | Role & Design Notes |
| :--- | :--- | :--- |
| **Core Engine** | `libsolarus` + `solarus-run` (C++, CMake) | Executes quests directly from a `data/` directory or a zipped `.solarus` / `.zip` archive containing `quest.dat` mounted through **PhysFS**. |
| **Scripting VM** | **LuaJIT** (default) or vanilla **Lua 5.1** (`SOLARUS_USE_LUAJIT=OFF`) | All gameplay logic, custom hero states, shaders, menus, and map events are scripted in Lua; engine exposes C++ entities, surfaces, and draw overrides (`entity:on_pre_draw` / `on_post_draw`). |
| **Platform / Media** | **SDL2** (`SDL2`, `SDL2_image`, `SDL2_ttf`), **OpenAL**, **libvorbis**, **libmodplug** (maintained fork), **GLM** | Cross-platform windowing, input, OpenGL shader rendering, and tracker/OGG audio playback across Windows, GNU/Linux, macOS, FreeBSD, RecalBox (Raspberry Pi), and Android. |
| **Launcher & Editor** | `solarus-launcher` + `solarus-quest-editor` (**QtWidgets** + **Qlementine 1.4**) | Optional Qt GUI (`SOLARUS_GUI=OFF` strips Qt for embedded/CLI builds). In 2025, the team explicitly **cancelled** a QtQuick/QML Launcher rewrite after rewriting the QtWidgets Launcher with dark mode and SVG icons via `Qlementine 1.4` ([Solarus 2025 retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/)). |
| **Licensing** | **GPL v3** (engine & editor code); **CC-BY-SA 4.0** (website/official resources) | Strong copyleft on engine source code; standalone quests distributed alongside the engine must respect GPLv3 obligations ([Solarus 2.1.1 page](https://www.solarus-games.org/news/2026-08-05-solarus-2-1-1-release/)). |

## 2. 2025–2026 Release Evolution (`2.0.0` → `2.1.4`)

| Release | Date | Headline Technical Changes | Source |
| :--- | :--- | :--- | :--- |
| **2.0.0** | 2025-04-01 | Four-year milestone: local multiplayer mode, revamped gamepad API, major Audio API upgrade, dark theme & SVG icons via `Qlementine 1.4`, Material for MkDocs docs site, Linux AppImage, RecalBox support. | [Solarus 2.0.0](https://www.solarus-games.org/news/2025-04-01-solarus-2-0-0-release/), [2025 Retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/) |
| **2.0.1 – 2.0.3** | 2025-07-23 – 2026-01-21 | Cross-platform stabilization (Windows, macOS, Linux editor + launcher builds), backward-compatibility fixes for 1.6 quests (teleportation, camera tracking, sprites, joypads, audio), reorganized editor mapping panels. | [Solarus 2.0.1](https://www.solarus-games.org/news/2025-07-23-solarus-2-0-1-release/), [Libregamewiki](https://libregamewiki.org/Solarus) |
| **2.1.0** | 2026-07-27 | 20th-anniversary release: **Audio Contexts** (`main`, `game`, `map`) with DSP effects (echo, reverb, high-pass/low-pass filters, flanger, chorus), Quest Editor **Brush** auto-tiling tool with automatic outline grouping, **"Solarus Ice"** physics overhaul (*A Link to the Past* feel), backward compatibility for `1.5`, `1.6`, and `2.0` quests. | [Solarus 2.1.0](https://www.solarus-games.org/news/2026-07-27-new-release-2-1-0-20-year-anniversary/) |
| **2.1.1 – 2.1.4** | 2026-08-05 – 2026-10-27 | Rapid stabilization: fixed crashes in the new context-based audio API, restored 1.6 controller input compatibility, fixed ice-tile spin-attack edge cases, fixed editor deleted-layer entity crashes and dialogue save failures, and fixed Android builds for `v2.1.0+`. | [Solarus 2.1.1](https://www.solarus-games.org/news/2026-08-05-solarus-2-1-1-release/), [v2.1.2](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.2), [v2.1.4](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4), [GitLab release-2.1.4](https://gitlab.com/solarus-games/solarus/-/tree/release-2.1.4) |

## 3. Design Trade-Offs, Failure Modes & Cross-Platform Implications

### Verified Strengths
- **Long-Lived Cartridge Backward Compatibility**: Solarus 2.1.x runs quests authored for `1.5`, `1.6`, and `2.0` by reading the quest's declared compatibility format in `quest.dat` ([Solarus 2.1.0](https://www.solarus-games.org/news/2026-07-27-new-release-2-1-0-20-year-anniversary/); [Solarus changelog](https://gitlab.com/solarus-games/solarus/-/blob/v2.0.0/changelog.md)). This mirrors ScummVM's multi-generation preservation model ([ScummVM 2026](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)).
- **Scoped Audio Contexts (`main` / `game` / `map`)**: Grouping sounds and music into lifecycle-bound contexts prevents dungeon reverb or underwater low-pass filters from leaking into pause menus (`main`) or global HUD cues (`game`), a much cleaner abstraction than flat global mixer channels (compare with [SDL3 Mixer 3.2.6 Audio Graph](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)).
- **Pragmatic UI Architecture**: Dropping the QtQuick/QML rewrite in favor of a refactored QtWidgets + `Qlementine 1.4` desktop stack avoided splitting maintainer bandwidth across two GUI stacks.

### Verified Failure Modes & Constraints
- **Post-Major-Feature Regression Risk**: Both `2.0.0` (requiring `2.0.1`–`2.0.3` for 1.6 quest compatibility, camera, joypad, and audio crashes) and `2.1.0` (requiring `2.1.1` within 9 days to fix crashes in the new audio-context API, 1.6 controller regressions, and deleted-layer editor crashes) illustrate that legacy-quest compatibility suites must run in CI before tagging minor/major releases ([Solarus 2.0.1](https://www.solarus-games.org/news/2025-07-23-solarus-2-0-1-release/); [Solarus 2.1.1](https://www.solarus-games.org/news/2026-08-05-solarus-2-1-1-release/)).
- **Mobile & Web Gaps**: Android support is explicitly described as maintained at lower priority than desktop (with an Android build fix landing in the `2.1.x` cycle on GitLab), and Solarus has no official WebAssembly/browser runtime—unlike LÖVE/Defold/WASM-4/Roc-Wasm hosts.
- **GPL v3 Boundary**: Because the engine is GPL v3, embedding `libsolarus` directly into non-GPL proprietary or permissively licensed monolithic apps is incompatible; distribution requires keeping the engine boundary GPLv3-compliant.

## 4. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Adopt 3-Tier Audio Contexts (`main` / `game` / `map`) in ROC Arcade Host Audio Contracts**: When extending `id-audio-mml` and our native/Wasm arcade host shells, model audio buses with explicit lifecycle scopes (`system/menu`, `game/hud`, `scene/room`) so per-room DSP filters (reverb, low-pass, echo) reset automatically on scene transitions without leaking into pause overlays.
2. **Versioned Cartridge Compatibility Declarations (`quest.dat` Pattern)**: Solarus's practice of displaying and honoring each quest's declared compatibility version inside `solarus-launcher` maps directly onto ROC Arcade `app.toml` manifests in `super/` and `store/`, enabling safe host-ABI evolution across our 370+ Roc apps without breaking older cartridges.
3. **Brush Auto-Tiling & Outline Grouping for Future Tilemap Tooling**: Alongside Tiled/LDtk pipelines ([Tiled and LDtk 2D Level Pipelines](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md); [ROC Arcade Tilemap Schema](./roc-arcade-tilemap-schema-and-hot-reload-starter.md)), Solarus 2.1's Brush tool shows the ergonomic payoff of auto-grouping painted tiles for automatic border/outline generation in 2D top-down adventure games.
4. **Automated Legacy-Cartridge Smoke Matrix**: Solarus's `2.0.0 → 2.0.1` and `2.1.0 → 2.1.1` controller/audio regression lessons reinforce keeping headless input-simulation tests (`game:simulate_key_pressed/released()` in Solarus; deterministic frame-step harnesses in ROC Arcade) gated in CI whenever host audio or input APIs change.

## 5. Verification & Sources

- [Solarus Official Site (Stable v2.1.4, Updated Oct 27, 2026)](https://www.solarus-games.org/)
- [Solarus 2.1.0 — 20th Anniversary Release Announcement (Jul 27, 2026)](https://www.solarus-games.org/news/2026-07-27-new-release-2-1-0-20-year-anniversary/)
- [Solarus 2.1.1 Release Notes (Aug 5, 2026)](https://www.solarus-games.org/news/2026-08-05-solarus-2-1-1-release/)
- [Solarus GitLab Releases (`v2.1.2` & `v2.1.4`)](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4)
- [Solarus GitLab `release-2.1.4` Tree (Android v2.1.0+ build fix)](https://gitlab.com/solarus-games/solarus/-/tree/release-2.1.4)
- [Solarus in 2025: Retrospective (Published May 3, 2026)](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/)
- [Solarus 2.0.0 Release Announcement (Apr 1, 2025)](https://www.solarus-games.org/news/2025-04-01-solarus-2-0-0-release/)
- [Solarus 2.0.1 Release Announcement (Jul 23, 2025)](https://www.solarus-games.org/news/2025-07-23-solarus-2-0-1-release/)
- [Solarus GitLab `v2.0.0` Changelog](https://gitlab.com/solarus-games/solarus/-/blob/v2.0.0/changelog.md)
- [Libregamewiki — Solarus](https://libregamewiki.org/Solarus)
