# EDuke32, Raze & the Build Engine (1995–2026): 2.5D Portal-Sector Architecture, Fixed-Point CON VM, `tsprite` Presentation Isolation, `Mapster32` Scripting, Vulkan/MoltenVK Unification, and the `BUILDLIC` vs. `GPLv2` Boundary for ROC Arcade

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Program / Tracking Refs**: `Refs #20785`, `Refs #28437`
- **Snapshot Date**: 2027-01-01
- **License Verification**: Hybrid **`GPLv2` (with linking exception) + non-free `BUILDLIC`** (Ken Silverman's original Build engine / non-GPL rendering code) ([FreeBSD Ports `games/eduke32`](https://www.freshports.org/games/eduke32), [`eduke32_libretro.info`](https://github.com/libretro/libretro-core-info/blob/master/eduke32_libretro.info))

---

## 1. Executive Summary

Ken Silverman's **Build Engine** (1995) and its two dominant 2026 descendant ecosystems—**`EDuke32`** (active through `20260807` snapshots, shipping _Duke Nukem 3D_, _VoidSW_/_Wangulator_, and _Ion Fury_ from a single source tree) and **`ZDoom/Raze`** (unifying _Duke Nukem 3D_, _Blood_, _Shadow Warrior_, _Redneck Rampage_, and _PowerSlave/Exhumed_ onto GZDoom's Vulkan/MoltenVK backend)—represent the high-water mark of **dynamic 2.5D portal-sector game-engine design** ([Build Engine Wikipedia](<https://en.wikipedia.org/wiki/Build_(game_engine)>), [FreeBSD `games/eduke32`](https://www.freshports.org/games/eduke32), [`ZDoom/Raze` GitHub](https://github.com/zdoom/raze)).

Unlike id Tech 1 (Doom), which compiled maps into static Binary Space Partition (BSP) trees that froze horizontal wall geometry at build time, Build renders **dynamic 2D polygonal sectors** with real-time movable walls, sloped floors/ceilings, voxel props, and non-Euclidean overlapping portals driven by metadata-tagged **Sector Effector** sprites. Equally instructive for **ROC Arcade (`#28437`)** are EDuke32's **deterministic 32-bit fixed-point CON scripting VM**, its **`tsprite` render-only proxy array** (which mutates visual presentation without corrupting simulation state), and **`Mapster32` (`M32`) programmable editor scripting**.

However, **Build Engine's hybrid `GPLv2` + non-free `BUILDLIC` licensing** creates a hard legal boundary: ROC Arcade must **never vendor `BUILDLIC` code**, instead treating Build/EDuke32/Raze strictly as an external runtime target (or architectural reference for clean-room Rust/Roc 2.5D portal-sector engines).

---

## 2. Core Build Engine Architecture (Dynamic Portal-Sectors vs. Static BSP)

### 2.1 Dynamic Sectors, Slopes, Portals & Voxels

- **Closed 2D Sector Polygons**: Levels are defined as connected 2D polygons (**sectors**) with independent floor and ceiling heights; all walls are strictly vertical, while angled ramps and roofs are represented as **sloped floors/ceilings** ([Build Engine Wikipedia](<https://en.wikipedia.org/wiki/Build_(game_engine)>)).
- **Real-Time Geometry Mutation**: Because Build skips Doom's precompiled static BSP tree, games can mutate sector vertex positions, floor/ceiling heights, and slopes at runtime—enabling earthquakes, rotating doors, collapsing buildings, and destructible walls (_Duke Nukem 3D_, _Blood_).
- **Overlapping & Non-Euclidean Sectors**: Sectors can overlap in 2D `(X, Y)` map coordinates (e.g., ventilation ducts above rooms, underwater layers, or impossible spaces where an interior is larger than its exterior footprint), **provided** two overlapping sectors are never simultaneously visible in the frustum (violating that invariant triggers a Hall-of-Mirrors artifact).
- **Sector Effectors (`lotag` / `hitag`)**: Dynamic world behaviors (lifts, teleporters, water submersion, linked camera portals) are authored in-map by placing reserved **Sector Effector** sprites carrying integer `lotag` and `hitag` metadata ([Build Engine Wikipedia](<https://en.wikipedia.org/wiki/Build_(game_engine)>), [Duke4.net Scripting](https://forums.duke4.net/topic/955-eduke32-scripting/page__st__3679)).
- **Hardware-Agnostic Voxel Props**: Late Build revisions allowed 2D art tiles to be swapped for 3D **voxels** (used for pickups/tombstones in _Blood_ and wall switches in _Shadow Warrior_, later inspiring Silverman's pure-voxel `Voxlap` engine; compare modern voxel sandbox design in [Luanti 5.10–5.18.1](./luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md)).

### 2.2 EDuke32 CON VM, `tsprite` Isolation & `Mapster32` Automation

- **Single-Threaded 32-Bit Fixed-Point CON VM**: Modern EDuke32 CON scripting centers on **`gamevars`**—signed **32-bit fixed-point integers** declared with explicit lifetime/ownership scope (`0` = global, `1` = per-player, `2` = per-actor) ([EDukeWiki Scripting](https://wiki.eduke32.com/wiki/Scripting)). Keeping the scripting VM strictly single-threaded and integer/fixed-point avoids floating-point desyncs across CPUs.
- **Additive Event Hooks**: Mods register additive `onevent` handlers (such as `EVENT_GAME`, `EVENT_DAMAGESPRITE`, `EVENT_ANALYZESPRITES`) rather than overwriting a single global tick function, letting multiple mods compose cleanly.
- **`tsprite` Presentation/Simulation Separation**: EDuke32 exposes a dedicated **`tsprite`** structure operating strictly inside the renderer's draw-list pass (`0..spritesortcnt-1`). Scripts can transform, hide, tint, or replace rendered sprites per-frame without mutating the canonical simulation `sprite[]` array ([EDukeWiki Scripting](https://wiki.eduke32.com/wiki/Scripting), [EDukeWiki Mapster32 Scripting](https://wiki.eduke32.com/wiki/Mapster32_Scripting)).
- **Programmable Level Editor (`Mapster32` / `.m32`)**: `Mapster32` embeds a CON-derived scripting dialect (`m32_autoexec.cfg`, `do` OSD command, implicit `.picnum` member access, `sort`/`for` loops) so level designers can script bulk sector repairs, procedural lighting placement, and map validation directly inside the editor.

---

## 3. Ecosystem Divergence in 2025–2026: `EDuke32` vs. `ZDoom/Raze` vs. Android `Zeta Touch`

| Dimension                     | `EDuke32` (`20260807` tree)                                                                                                                                                      | `ZDoom/Raze` (GZDoom-backed)                                                                                                                                | `Zeta Touch` (`v4.1`, Dec 2026)                                                                            |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Supported Games**           | _Duke Nukem 3D_, _VoidSW_ (_Shadow Warrior_ + `Wangulator`), _Ion Fury_ (`FURY=on`)                                                                                              | _Duke Nukem 3D_, _Blood_ (`NBlood`), _Shadow Warrior_ (`SWP`/`VoidSW`), _Redneck Rampage_ (`Rednukem`), _PowerSlave/Exhumed_ (`PCExhumed`), _NAM_, _WW2 GI_ | Android frontend bundling both **Raze** and **EDuke32** (including _Ion Fury_ & early 64-bit _OpenBlood2_) |
| **Renderer & Platform Stack** | Classic software + OpenGL (`Polymost` / `Polymer`); SDL2; FreeBSD/Linux/Windows/libretro (`eduke32_libretro`)                                                                    | GZDoom unified **Vulkan** (`HAVE_VULKAN=ON` default) + OpenGL + macOS **MoltenVK `1.4.2`**                                                                  | Android native touch/gamepad runtime (OpenGL ES; high-end device required for _Ion Fury_ GL)               |
| **Modding & Fidelity Focus**  | Authoritative CON / `Mapster32` / _Ion Fury_ compatibility & total conversions                                                                                                   | Unified cross-game UI, input, audio, and modern Vulkan pipeline across 5+ Build titles                                                                      | Portable multi-engine Android launcher (`grp`/`pk3`/`pk4`/`zip` user-supplied game data)                   |
| **Primary Sources**           | [FreeBSD `games/eduke32`](https://www.freshports.org/games/eduke32), [`eduke32_libretro.info`](https://github.com/libretro/libretro-core-info/blob/master/eduke32_libretro.info) | [`ZDoom/Raze` GitHub](https://github.com/zdoom/raze)                                                                                                        | [Open Touch Gaming — Zeta Touch](https://opentouchgaming.com/zeta-touch/)                                  |

---

## 4. Licensing Boundary (`BUILDLIC` vs. `GPLv2`) & Engineering Failure Modes

1. **Non-Free `BUILDLIC` Contamination Risk**: Although EDuke32's port/game layer is `GPLv2` (with a linking exception), Ken Silverman's core Build engine and non-GPL rendering code remain governed by **`BUILDLIC`**—a non-free license restricting commercial use and redistribution ([Duke4.net License Thread](https://forums.duke4.net/topic/12527-eduke32-is-under-gnu-gpl-and-build-but-how/), [`eduke32_libretro.info`](https://github.com/libretro/libretro-core-info/blob/master/eduke32_libretro.info)). Distributions (like FreeBSD Ports) explicitly ship both `GPLv2` and `BUILDLIC` files. ROC Arcade (`MIT`/`Apache-2.0`) must **never** copy or statically link `BUILDLIC` code.
2. **Allocator Macro Collisions (`mimalloc-override.h`)**: Downstream packaging logs for `eduke32` document Clang 17+ build failures caused by `mimalloc-override.h` macro-redefining `malloc()` inside C++ standard headers, requiring `mimalloc` override suppression ([FreeBSD `games/eduke32`](https://www.freshports.org/games/eduke32)).
3. **Tiling Window Manager Fullscreen Resize Bugs**: In tiling WMs (`dwm`, `fvwm`), moving fullscreen SDL2 windows across monitors failed to trigger swapchain/viewport resize in `eduke32` until patched downstream in Nov 2026 ([FreeBSD `games/eduke32`](https://www.freshports.org/games/eduke32)).
4. **Overlapping-Sector Visibility Fragility**: Because overlapping 2.5D sectors rely on author-enforced line-of-sight separation rather than a true 3D depth/portal graph, subtle camera or mod changes can expose Hall-of-Mirrors rendering glitches.

---

## 5. Actionable Lessons for ROC Arcade (`#28437`)

1. **Adopt `tsprite`-Style Render-List Isolation in ROC Arcade's Host ABI**: Separate canonical deterministic simulation state (`sprite[]`, fixed-point coordinates) from per-frame renderer presentation transforms (`tsprite[]`) so visual effects, interpolation, camera shake, and mod cosmetics never pollute rollback snapshots (compare [Easel Incremental Rollback](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md) and [Libretro Core ABI & Serialization Quirks](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)).
2. **Enforce Fixed-Point Integer Scoped Vars (`global` / `per-player` / `per-actor`) for Mod VMs**: EDuke32's 3-tier `gamevar` scoping (`0`/`1`/`2`) provides a clean, cache-friendly state partition that maps directly onto deterministic ECS/rollback storage without heap-allocating per-entity script objects (compare [IKEMEN GO ZSS/Lua](./ikemen-go-v10-2026-mit-fighting-arcade-engine-zss-lua-vulkan-rollback-netplay-and-android-for-roc-arcade-2026.md) and [OpenBOR `PAK` ABI](./openbor-v40-build-7533-to-8025-and-fartsbor-2026-bsd-2d-beatemup-engine-pak-abi-drift-multi-engine-libretro-dispatch-and-roc-arcade-2026.md)).
3. **Make Level Editors Scriptable with the Same Language as Gameplay (`Mapster32` Pattern)**: Exposing ROC Arcade's map/cartridge authoring tools to the same deterministic scripting dialect enables automated level linting, portal-visibility validation, and batch asset transforms.
4. **Track `license_compatibility` Explicitly in ROC Arcade Catalog Entries**: Classify `EDuke32` / `Raze` under `non_free_upstream_engine_license` (`BUILDLIC + GPLv2`) so ROC Arcade can dispatch to external user-installed engines/cores (`eduke32_libretro`, `Raze`, `Zeta Touch`) without ever bundling `BUILDLIC` code.

---

## 6. Related Entries in This Catalog

- [Libretro & RetroArch Core ABI, Serialization Quirks & Run-Ahead](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
- [OpenBOR `v4.0` & Multi-Engine Libretro Dispatch](./openbor-v40-build-7533-to-8025-and-fartsbor-2026-bsd-2d-beatemup-engine-pak-abi-drift-multi-engine-libretro-dispatch-and-roc-arcade-2026.md)
- [IKEMEN GO `v1.0` Fighting Engine, ZSS/Lua, Vulkan & Android](./ikemen-go-v10-2026-mit-fighting-arcade-engine-zss-lua-vulkan-rollback-netplay-and-android-for-roc-arcade-2026.md)
- [Luanti `5.10`–`5.18.1` Voxel Platform, Mod Sandbox & Wasm OPFS](./luanti-510-to-5181-2024-2026-voxel-platform-mod-sandbox-sscsm-luma-flint-and-wasm-opfs-for-roc-arcade-2026.md)
- [Easel (Dec 2026) Incremental Rollback & Language-Level Determinism](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
- [MicroW8 WebAssembly Size-Coding Fantasy Console (2025–2026)](./microw8-webassembly-size-coding-fantasy-console-2025-2026-320x240-256kb-uw8-base-module-compression-curlywas-libretro-unlicense-and-vs-wasm-4-firefly-zero-and-vircon32-for-roc-arcade-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 7. Primary Sources

- Build Engine & EDuke32 Documentation — [Build (game engine) — Wikipedia](<https://en.wikipedia.org/wiki/Build_(game_engine)>), [EDukeWiki — CON Scripting & `gamevars`/`tsprite`](https://wiki.eduke32.com/wiki/Scripting), [EDukeWiki — `Mapster32` Scripting](https://wiki.eduke32.com/wiki/Mapster32_Scripting), [FreeBSD FreshPorts — `games/eduke32` (`20260807`, `GPLv2` + `BUILDLIC`, `VoidSW`/`FURY`)](https://www.freshports.org/games/eduke32), [`libretro-core-info/eduke32_libretro.info`](https://github.com/libretro/libretro-core-info/blob/master/eduke32_libretro.info), and [Duke4.net — `BUILDLIC` vs. `GPLv2` Discussion](https://forums.duke4.net/topic/12527-eduke32-is-under-gnu-gpl-and-build-but-how/).
- Raze & Android Ports — [`ZDoom/Raze` GitHub (Vulkan + MoltenVK `1.4.2`, multi-game Build port)](https://github.com/zdoom/raze) and [Open Touch Gaming — `Zeta Touch` `v4.1` (Dec 2026, Android Raze & EDuke32)](https://opentouchgaming.com/zeta-touch/).
