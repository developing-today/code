# Solarus `2.0` to `2.1.4` (2025–2026): C++/LuaJIT 2D ARPG Engine, `.solarus` Quest Cartridges, Format-Versioned Compatibility, and GPLv3 Boundary for ROC Arcade

- **Slug**: `solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b075`
- **Status**: `r1` (deep-dive engine & cartridge architecture audit)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [EasyRPG Player 0.8.2 "Haste" (Dec 2026), liblcf, SDL3, and GPLv3/MIT Boundary](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md)
  - [Linux Handheld CFW (2026) and PortMaster Packaging](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
  - [LÖVE 12.0 Milestone (2025–2026) and HiDPI/Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
  - [GB Studio 4.2 to 4.3.2 GBVM Bytecode and Cartridge Authoring](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
  - [ScummVM 2026 CalVer MetaEngine and Multi-Engine Preservation](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
  - [Tiled and LDtk 2D Level Pipelines for ROC Arcade](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)

## Executive Summary

**Solarus** (`v2.0.0` released April 1, 2025 through **`v2.1.4`** updated October 27, 2026) is a lightweight, GPLv3-licensed C++ and **LuaJIT** 2D action-RPG engine maintained by the Solarus Labs non-profit ([Solarus Homepage](https://www.solarus-games.org/), [Solarus 2025 Retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/), [GitLab `v2.1.4` Release](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4)). While historically famous for 16-bit Zelda-style fangames, Solarus `2.x` matured into a general-purpose 2D ARPG runtime with a monorepo architecture (`solarus` engine + `solarus-launcher` + `solarus-quest-editor`), **local multiplayer**, **format-versioned cartridge compatibility** (`quest.dat`), a context-based audio API, and commercial indie adoption on Steam (e.g., Max Mraz's Souls-like *Tombwater*) ([Solarus 2025 Retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/)).

For the **ROC Arcade Catalog (`#28437`)**, Solarus is an unusually instructive architectural mirror: it pairs a **self-contained `.solarus` zip cartridge** (mounted via PhysFS) with a unified desktop launcher and an explicit **format-version compatibility shim** so `1.5`/`1.6` cartridges keep running unmodified on `2.x` engines — while its **paused Wasm port**, **lagging `1.6.5` PortMaster runtime**, and **GPLv3 copyleft engine boundary** highlight the exact traps ROC Arcade's permissive Rust/Wasm/Android host must avoid.

## Architecture & Evolution (`1.6` → `2.0` → `2.1.4`)

### 1. Runtime Stack & `.solarus` Quest Cartridge Model

- **Native Core & Dependencies (Verified)**: Written in C++ (`GPLv3`), Solarus links **SDL2** (windowing/input), **OpenGL / OpenGL ES** (`SOLARUS_GL_ES=ON`), **OpenAL** + **Ogg Vorbis** + a Solarus-maintained fork of **libmodplug** (for `.it` tracker music looping), **PhysFS** (virtual filesystem), **GLM**, and **LuaJIT** by default (with vanilla Lua `5.1` fallback via `SOLARUS_USE_LUAJIT=OFF` on architectures without LuaJIT) ([Solarus Compilation Docs](https://github.com/capsterx/solarus/blob/release-1.6.4/compilation.md), [FreshPorts `games/solarus`](https://www.freshports.org/games/solarus/)).
- **Cartridge Packaging (Verified)**: Every Solarus game ("quest") is either a `data/` directory or a single zip archive named `data.solarus` (or `*.solarus` / `*.zip`) containing a declarative **`quest.dat`** manifest (declaring quest format version, title, resolution, and metadata), Lua scripts, tilesets, maps, sprites, GLSL shaders, and audio assets ([Solarus Compilation Docs](https://github.com/capsterx/solarus/blob/release-1.6.4/compilation.md), [Solarus `v2.0.0` Changelog](https://gitlab.com/solarus-games/solarus/-/blob/v2.0.0/changelog.md)).
- **Unified Monorepo & Tooling (`2.0+`, Verified)**: Starting in `2.0`, Solarus consolidated the engine, `solarus-launcher`, and `solarus-quest-editor` into a single CMake monorepo, cancelled a planned QtQuick/QML launcher rewrite in favor of a refactored **QtWidgets** UI styled with **Qlementine 1.4.2** (dark theme + SVG icons), and shipped native Linux AppImage/tarball, macOS `x64`/`arm64` DMG, and Windows `x64` packages ([Solarus 2025 Retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/), [GitLab `v2.1.4` Release](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4)).

### 2. Headline `2.0` → `2.1.4` Engine Changes

1. **Multi-Hero / Multi-Camera Local Multiplayer (Verified)**: `2.0` overhauled teleportation and camera ownership so multiple heroes and cameras can coexist across loaded maps. `hero:teleport()` now moves the linked camera instead of recreating one, and camera-surface drawing (`entity:set_draw_override()`, `entity:on_pre_draw()`) shifted from screen coordinates to **map coordinates** so camera scaling and rotation work without manual offset subtraction ([v1.6 → v2.0 Migration Guide](https://docs.solarus-games.org/tutorials/migration/from-v1-6-to-v2-0/)).
2. **Named Gamepad API & Format-Versioned Compatibility Layer (Verified)**: `2.0` replaced numeric joypad indices with semantic button/axis names (`on_joypad_button_pressed(button_name, joypad)`), and stopped auto-saving controls by default because multi-hero/custom-command bindings cannot fit a single-hero schema (opt-in legacy mode via `game:set_legacy_controls_storage(true)`). Crucially, quests declaring format `1.5` or `1.6` in `quest.dat` automatically receive the legacy numeric callback signature and legacy control storage when executed on Solarus `2.x` ([v1.6 → v2.0 Migration Guide](https://docs.solarus-games.org/tutorials/migration/from-v1-6-to-v2-0/)).
3. **Context-Based Audio API & `2.1.x` Stabilization (Verified)**: `2.0` introduced a reworked audio API using audio contexts, with `2.1` adding audio processing effects and `2.1.1`–`2.1.4` (Aug–Oct 2026) fixing audio-context crashes, `1.6` controller regressions, ice-tile spin-attack bugs, and editor deleted-layer / dialogue-save crashes ([Solarus 2.1.1](https://www.solarus-games.org/news/2026-08-05-solarus-2-1-1-release/), [Solarus 2.1.4](https://www.solarus-games.org/news/2026-09-08-solarus-2-1-4-release/)).

## Design Trade-Offs & Failure Modes

| Dimension | Solarus `2.1.4` Approach | Trade-Off / Failure Mode | ROC Arcade Takeaway |
| :--- | :--- | :--- | :--- |
| **Cartridge Format** | `.solarus` zip archive mounted via PhysFS with `quest.dat` format version | Clean single-file distribution & automatic `1.5`/`1.6` compatibility shims; lacks cryptographic signing or deterministic replay headers | Adopt explicit `format_version` shims in ROC Arcade cartridge manifests so old cartridges never break when host APIs evolve |
| **Scripting VM** | LuaJIT (fallback Lua 5.1) | Fast 60 Hz frame scripting, but dynamic Lua typing allows silent runtime nil/type errors (hence `2.0` tightening optional booleans) | Roc's static type system + pure state step eliminates runtime script crashes while preserving cartridge portability |
| **License Boundary** | Engine is **GPLv3**; `.solarus` quest data/Lua scripts can be separately licensed (e.g., commercial Steam *Tombwater*) | Clean separation allows commercial games via standalone `solarus-run` binaries, but prevents embedding Solarus C++ code into MIT/Apache hosts | Keep ROC Arcade host permissive (MIT/Apache); treat GPLv3 engines (`Solarus`, `EasyRPG`) as external reference/launcher targets only |
| **Web / Wasm Support** | **Solarus WASM put on hold in 2025** | C++/SDL2/OpenAL/LuaJIT/PhysFS dependency graph makes browser builds high-maintenance for a small non-profit team | Keeping ROC Arcade's host thin (Rust + `wgpu`/`SDL3` + Wasm-first) avoids the "native-first, Wasm-stalled" trap |
| **Handheld / Mobile Parity** | RecalBox supported; Android lower priority; PortMaster `aarch64` still on `Solarus 1.6.5` (`1.8 MB` `.squashfs`) | `2.x` quests cannot run on handhelds stuck on `1.6.5` shared runtimes ([PortMaster Runtimes](https://portmaster.games/installation/runtimes/)) | Ship ROC Arcade's Wasm/Android/Linux runtimes from the same CI pipeline so handheld and mobile never lag desktop by a major version |

## Cross-Platform, Wasm & Android Implications

- **Desktop (Windows / macOS / Linux)**: First-class support with official `v2.1.4` packages for Windows `x64`, macOS `x64` and Apple Silicon `arm64` DMGs, and Linux `x64` tarballs/AppImages ([GitLab `v2.1.4` Release](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4)).
- **Android (`Launchpad` / `id` relevance)**: Solarus Android remained under maintenance in 2025–2026 (UI work and build fixes) rather than a primary release target, and LuaJIT + native C++ dependencies require explicit Android `arm64-v8a` / 16 KB page-size ELF alignment care ([Solarus 2025 Retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/)).
- **WebAssembly**: Explicitly **on hold** as of the 2025–2026 retrospective — a clear cautionary data point showing how C++/LuaJIT/OpenAL stacks struggle to maintain parity in browsers compared to Wasm-native engines ([Solarus 2025 Retrospective](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/)).
- **Linux Handhelds**: PortMaster's `aarch64` runtime catalog proves how tiny a stripped 2D C++ runtime can be (`1.8 MB` for `Solarus 1.6.5` `.squashfs`), though upgrading handheld runtimes to `2.1.4` remains an ecosystem gap ([PortMaster Runtimes](https://portmaster.games/installation/runtimes/)).

## Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Adopt `quest.dat`-Style Format-Versioned Compatibility Shims**: Solarus's cleanest engineering win in `2.0` is letting `1.5`/`1.6` cartridges keep running via a declared manifest format version (translating new named gamepad events back to legacy button indices when an older cartridge loads). ROC Arcade's cartridge manifest should declare an explicit `abi_version` so input/audio/camera host upgrades never strand older cartridges.
2. **Coordinate-Space Contract for Camera Transforms**: Solarus's `2.0` migration from screen-space to **map-space** draw overrides (`entity:on_pre_draw`) when adding camera zoom/rotation is a direct lesson for ROC Arcade's 2D renderer: standardize on world/map coordinates in the cartridge draw API from day one so camera shake, zoom, and split-screen multiplayer require zero cartridge rewrites.
3. **Launcher + Editor + Single-File Cartridge Ergonomics**: Bundling a quest/cartridge as either an unpacked `data/` directory (for fast local editing) or a single `.solarus` zip archive (for catalog distribution) mirrors how ROC Arcade should support both live directory dev mode and immutable content-addressed cartridge bundles.
4. **Verified Facts vs. Unverified Claims**:
   - *Verified*: Solarus `2.0.0` (Apr 1, 2025) through `2.1.4` (Sep 8 / Oct 27, 2026), GPLv3 license, C++/LuaJIT/SDL2/OpenAL/PhysFS/libmodplug stack, QtWidgets + Qlementine `1.4.2` monorepo, multi-hero/multi-camera `2.0` refactor, `1.5`/`1.6` format compatibility layer, Wasm port on hold, PortMaster `1.6.5` `1.8 MB` runtime.
   - *Unverified / Gap*: Formal frame-time benchmarks comparing Solarus `2.1.4` LuaJIT vs. vanilla Lua `5.1` on ARM64 handhelds or Android 16 KB page-size devices have not been published upstream.

## Primary Citations & References

1. [Solarus Official Homepage](https://www.solarus-games.org/) — Stable `2.1.4` (updated Oct 27, 2026) overview.
2. [Solarus in 2025: Retrospective (Mar 5, 2026)](https://www.solarus-games.org/news/2026-03-05-solarus-in-2025-a-retrospective/) — `2.0` launch (Apr 1, 2025), multiplayer, Qlementine `1.4.2` QtWidgets rewrite, Android status, Wasm on hold, *Tombwater* Steam release, and `2.1` roadmap.
3. [Solarus Documentation — Migrating from v1.6 to v2.0](https://docs.solarus-games.org/tutorials/migration/from-v1-6-to-v2-0/) — Named joypad API, `quest.dat` `1.5`/`1.6` compatibility layer, multi-camera teleportation, and map-coordinate drawing.
4. [Solarus GitLab Release `v2.1.4` (Sep–Oct 2026)](https://gitlab.com/solarus-games/solarus/-/releases/v2.1.4) — Official desktop packages (`windows-x64`, `macos-x64`, `macos-arm64`, `linux-x64`).
5. [Solarus `2.1.1` Release News (Aug 5, 2026)](https://www.solarus-games.org/news/2026-08-05-solarus-2-1-1-release/) — Context-based audio crash fix, `1.6` controller compatibility fix, ice-tile spin-attack fix.
6. [Solarus `2.1.4` Release News (Sep 8, 2026)](https://www.solarus-games.org/news/2026-09-08-solarus-2-1-4-release/) — Maintenance engine/editor/launcher release.
7. [Solarus `2.0.1` Release News (Jul 23, 2025)](https://www.solarus-games.org/news/2025-07-23-solarus-2-0-1-release/) — `1.6` backward-compatibility stabilization and Solarus 2 indie projects.
8. [Solarus Compilation Documentation](https://github.com/capsterx/solarus/blob/release-1.6.4/compilation.md) — GPLv3 license, `.solarus` zip/directory quest format, SDL2/OpenAL/LuaJIT/PhysFS/libmodplug dependencies.
9. [FreshPorts — `games/solarus` (`2.1.4`)](https://www.freshports.org/games/solarus/) — Monorepo `solarus-launcher` subproject merge and `LUAJIT` build option.
10. [PortMaster Wiki — Shared Runtimes](https://portmaster.games/installation/runtimes/) — `Solarus 1.6.5` `aarch64` `1.8 MB` `.squashfs` handheld runtime entry.
