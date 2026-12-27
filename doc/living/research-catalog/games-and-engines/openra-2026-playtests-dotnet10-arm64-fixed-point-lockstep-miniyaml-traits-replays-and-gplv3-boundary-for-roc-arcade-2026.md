# OpenRA (`Playtest 20260222`–`20261026`): `.NET 10` & Native ARM64, Fixed-Point Deterministic Lockstep (`WPos`/`CPos`), `MiniYAML` Trait Composition, `Sheet.dirtyRegion` Concurrency Failure Modes & GPL-3.0 Boundary for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines
- **Batch**: `research-library-lane1-b102-v1`
- **Researched**: 2026-12-26
- **Scope**: Deterministic lockstep RTS engine architecture, fixed-point simulation, declarative `MiniYAML` trait composition & Mod SDK, replay/save-state verification, 2026 `.NET 10`/ARM64 playtest cycle, and ROC Arcade Catalog (`#28437`) lessons
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

**OpenRA** (GPL-3.0, 18.0k+ GitHub stars) is one of the most battle-tested open-source **deterministic lockstep real-time strategy (RTS)** engines in production, powering modernized, cross-platform reimplementations of _Red Alert_, _Tiberian Dawn_, _Dune 2000_, and a broad Mod SDK ecosystem (such as _nuRA2_ for _Red Alert 2_ / _Yuri's Revenge_). During its **2026 playtest cycle** (`Playtest 20260222` → `Playtest 20261011` → `Playtest 20261026`), OpenRA completed a major runtime and content milestone:

1. **`.NET 10` runtime migration + native ARM64 packaging (`Playtest 20261011`, Oct 11, 2026)**: Added native **Windows on ARM** and **Linux `aarch64` AppImage** builds alongside x64 Windows, macOS, and Linux, while preserving cross-platform deterministic lockstep multiplayer and replay compatibility.
2. **Complete _Dune 2000_ campaign, random map generators & save/replay overhauls (`Playtest 20261011`–`20261026`)**: Shipped the final batch of Atreides and Ordos missions, integrated procedural random map generation for both Skirmish and Multiplayer, added a Path Tiler editor tool and QuickSave/timed auto-save support, fixed maximum-speed replay stuttering, and resolved bot-replay/save crashes in `Playtest 20261026`.
3. **Real-world failure modes worth studying for ROC Arcade**: The October–November 2026 playtests surfaced two instructive engineering traps: a **cross-thread `Sheet.dirtyRegion` race condition** (`#22716`) triggered only when non-ASCII glyphs (e.g., Simplified Chinese `Noto Sans SC`) missed the ASCII glyph pre-cache under `ThreadedGraphicsContext`, and a **save-game `MiniYAML` empty-field parse crash** (`#22652`) when `FieldLoader` encountered an empty `CPos` value (`DefenseCenter`).

For **ROC Arcade (`#28437`)**, OpenRA provides a concrete architectural blueprint for **integer fixed-point world coordinates**, **declarative data-driven trait composition**, **compact order-log deterministic replays**, and **clean clean-room GPL-3.0 licensing boundaries**.

---

## 2026 Playtest Cycle & Platform Modernization

| Milestone                       | Date         | Key Capabilities, Content & Fixes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Playtest 20260222`**         | Feb 22, 2026 | Early-2026 playtest baseline (full-sheet `SetData` texture uploads prior to partial `dirtyRegion` optimization).                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **`Playtest 20261011`**         | Oct 11, 2026 | **Moved engine to `.NET 10`**; added native **Windows on ARM** and **Linux `aarch64` AppImages**; completed the entire _Dune 2000_ campaign (Atreides & Ordos missions); overhauled save/load UI with QuickSave & timed auto-saves; integrated random map generators (Skirmish & Multiplayer) and Path Tiler editor tool; fixed max-speed replay stuttering, Attack Move target-preference bugs, and low-DPI zoom fuzziness; upgraded AI bots (expansion bases, defense placement, aircraft rearming); added _Tiberian Dawn HD_ remastered vs. classic asset toggle. |
| **`Playtest 20261026`**         | Oct 26, 2026 | Release-candidate playtest fixing multiplayer lobby crashes with non-downloaded maps, **crashes in replays and game saves containing bots**, _Dune 2000_ mission fixes (`harkonnen-6a`/`6b`), Lua doc fixes, and update rules.                                                                                                                                                                                                                                                                                                                                       |
| **Post-`20261026` Regressions** | Oct–Nov 2026 | **`#22652`**: `OpenRA.YamlException` (`FieldLoader` parsing empty string into `CPos` `DefenseCenter` on save load). **`#22716`**: `Nullable<Rectangle>.Value` race in `Sheet.GetTexture()` under `ThreadedGraphicsContext` when uncached CJK glyphs trigger concurrent texture-sheet updates.                                                                                                                                                                                                                                                                        |

_Sources: [OpenRA Playtest 20261011 Announcement (Oct 11, 2026)](https://www.openra.net/news/playtest-20261011/), [OpenRA Homepage / Playtest 20261026](https://www.openra.net/), [PlayingTux Coverage (Oct 11, 2026)](https://playingtux.com/en/articles/2026/10/openra-playtest-20261011-available/), [OpenRA Issue #22652 (Oct 19, 2026)](https://github.com/OpenRA/OpenRA/issues/22652), [OpenRA Issue #22716 (Nov 9, 2026)](https://github.com/OpenRA/OpenRA/issues/22716)._

---

## Core Architecture: Fixed-Point Lockstep, `MiniYAML` Traits & Lua Scripting

### 1. Cross-Platform Deterministic Lockstep (`WPos`, `CPos`, `WAngle`)

OpenRA avoids IEEE-754 floating-point divergence across x86_64/ARM64 CPUs and Windows/macOS/Linux JITs by expressing simulation space in **integer fixed-point types**:

- **`WPos`** (world position, e.g., `Actor.CenterPosition`) and **`WPos/tick`** velocities ([OpenRA Traits Docs](https://docs.openra.net/en/playtest/traits/); [TruCo OpenRA Snapshot](https://truco.dev/)).
- **`CPos`** (discrete map cell coordinates, e.g., AI `DefenseCenter` in `#22652`).
- **`WAngle`** (integer 1D world angle for deterministic turning and projectile trajectories).

Because every client executes the exact same tick order over an identical stream of player `Order` structs, **multiplayer bandwidth scales with player commands rather than unit counts**, and **full-match replays** are simply compact serialized order logs that play back identically across Windows, Linux, and macOS ([nuRA2 / OpenRA Lockstep Overview](https://github.com/themuffinator/nuRA2)).

### 2. Declarative `MiniYAML` Trait Composition & Mod SDK Trade-Offs

OpenRA models every unit, building, and world rule as an `Actor` composed of reusable C# **Traits** wired together via indentation-based **`MiniYAML`** (`mod.yaml`, rulesets, and map-embedded `RuleDefinitions` in [`Map.cs`](https://github.com/OpenRA/OpenRA/blob/bleed/OpenRA.Game/Map/Map.cs)):

- **Strengths**: Clean separation of engine mechanics from game balance/data; a single engine binary hosts completely different RTS titles (_Red Alert_, _Tiberian Dawn_, _Dune 2000_, _Red Alert 2_ mods) and supports mod-specific assets without loading original Win32 executables or unsafe DLL hooks.
- **Structural trade-off**: Community modders note that **OpenRA's Lua scripting is scoped to individual maps** (custom map scripts do not persist across map switches), so introducing genuinely new cross-map gameplay mechanics requires writing new C# traits and recompiling a Mod SDK assembly rather than shipping pure script cartridges ([PPM Forums Analysis, Jun 12, 2026](https://ppmforums.com/topic-74602/ra2yr-inspired-rts-engine-powered-by-ai/)).

---

## Failure Modes & Operational Lessons (2026 Case Studies)

| Failure Mode                                      | Observed Mechanism (2026)                                                                                                                                                                                                                                                                                                                                            | Engineering Takeaway for ROC Arcade                                                                                                                                                           |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Partial-upload texture atlas race (`#22716`)**  | `Playtest 20261026` added `Sheet.dirtyRegion` (`Nullable<Rectangle>`) for partial GPU uploads; `ThreadedGraphicsContext` turned `texture.Size` into a blocking cross-thread round-trip, widening a race window where a background `SelectMap` text-measurement thread mutated `dirtyRegion` on uncached CJK glyphs while the render thread read `dirtyRegion.Value`. | Never share mutable texture-atlas dirty state across UI-measurement and render threads; test every glyph atlas with **non-ASCII / CJK scripts** in CI, not just pre-cached ASCII.             |
| **Strict save-state parser fragility (`#22652`)** | Loading a _Dune 2000_ save threw `OpenRA.YamlException` when `FieldLoader` tried to parse an empty string `""` into `CPos` (`DefenseCenter`).                                                                                                                                                                                                                        | Treat save-game and replay schemas as versioned, fuzz-tested contracts—run round-trip save/load fuzzing with bots enabled before every release.                                               |
| **Lockstep vs. Rollback latency profile**         | Deterministic lockstep is ideal for high-entity-count RTS games (hundreds/thousands of units where full-state snapshots are expensive), but adds input delay proportional to the slowest peer's RTT and stalls when any peer drops frames.                                                                                                                           | Use **rollback (`GGRS` / `Lightyear`)** for 1–4 player twitch arcade cartridges with small state footprints, and reserve **deterministic lockstep** for large-entity strategy/sim cartridges. |

---

## Cross-Platform, Wasm & Licensing Boundary (`GPL-3.0`)

- **Desktop & ARM64**: `.NET 10` brings first-class x64 and ARM64 support on Windows, macOS, and Linux (`aarch64` AppImages).
- **Wasm / Mobile gap**: OpenRA is a desktop `.NET` + OpenGL/SDL engine without an official browser Wasm or Android mobile target—unlike Rust/Wasm-first hosts or Roc Arcade's target matrix (Desktop + Web/Wasm + Android).
- **Strict `GPL-3.0` clean-room boundary**: OpenRA is licensed under **[GPL-3.0](https://github.com/openra/openra)**. Treat OpenRA strictly as an architectural reference and benchmark—do **not** copy C# source, `MiniYAML` parser code, or GPL-3.0 trait implementations into permissively licensed `developing-today/code` crates or ROC Arcade hosts.

---

## Concrete Recommendations for ROC Arcade (`#28437`)

1. **Adopt Integer Fixed-Point Spatial Types in Strategy/Sim Cartridges**: Mirror OpenRA's `WPos`/`CPos`/`WAngle` discipline inside Roc pure-simulation modules so replays and multiplayer stay bit-identical across x86_64, ARM64, and `wasm32` without relying on platform float rounding.
2. **Avoid Map-Scoped Scripting Traps**: Unlike OpenRA's map-local Lua scripts, ensure ROC Arcade's cartridge ABI lets a single pure-Roc cartridge carry both declarative data schemas and reusable cross-level simulation rules without host recompilation.
3. **Add Non-ASCII Glyph Atlas & Bot Save/Load Round-Trip Tests to Host CI**: Directly prevent OpenRA's `#22716` (CJK glyph atlas race) and `#22652` (empty-field save deserialization crash) by including CJK text rendering under multithreaded hosts and automated save/load/replay round-trips with AI actors in ROC Arcade's headless verification suite.
4. **Match Netcode to Entity Count**: Keep rollback (`GGRS` / `Lightyear`) as the default for low-state action/arcade cartridges, and document an optional **deterministic lockstep order-log mode** for future RTS/tactics cartridges in the ROC Arcade catalog.

---

## Related Research Catalog Documents

- [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
- [`GGRS` & Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, State Checksums & Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [`Lightyear` `0.28`–`0.31`, Bevy `0.20` Replicon, Deterministic Late-Join & JSONL Desync Tracing vs. `GGRS` for ROC Arcade (2026)](./lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md)
- [MonoGame `3.8.3`–`3.8.5` & FNA (2025–2026): NativeAOT, DX12/Vulkan Milestone & XNA Indie Preservation](./monogame-383-to-385-and-fna-2025-2026-nativeaot-dx12-vulkan-milestone-and-xna-indie-preservation-2026.md)
- [Flecs `v4.1`–`v4.2` (2025–2026): C99 Archetype ECS, Non-Fragmenting Hierarchies, Reactive Script Shell & Wasm for ROC Arcade](./flecs-v41-to-v42-2025-2026-c99-archetype-ecs-non-fragmenting-hierarchies-reactive-script-shell-and-wasm-for-roc-arcade-2026.md)
- [Solarus `2.0`–`2.1.4` (2025–2026): C++/Lua 2D ARPG Engine, Quest Archives, Launcher & GPLv3 Boundary for ROC Arcade](./solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md)

---

## Primary Sources

- [OpenRA Official Repository (GPL-3.0)](https://github.com/openra/openra)
- [OpenRA — Playtest 20261011 Release Notes (`.NET 10`, ARM64, Dune 2000, Oct 11, 2026)](https://www.openra.net/news/playtest-20261011/)
- [OpenRA Homepage (`Playtest 20261026` Release Candidate Notes)](https://www.openra.net/)
- [OpenRA Playtest Traits Documentation (`WPos`, `WAngle`, `TilingPathTool`)](https://docs.openra.net/en/playtest/traits/)
- [OpenRA `Map.cs` (`MiniYaml` `RuleDefinitions` Source)](https://github.com/OpenRA/OpenRA/blob/bleed/OpenRA.Game/Map/Map.cs)
- [OpenRA Issue #22716 — `Sheet.GetTexture()` `dirtyRegion` Race under `ThreadedGraphicsContext` (Nov 9, 2026)](https://github.com/OpenRA/OpenRA/issues/22716)
- [OpenRA Issue #22652 — Save-Game `FieldLoader` `CPos` `YamlException` (Oct 19, 2026)](https://github.com/OpenRA/OpenRA/issues/22652)
- [nuRA2 — OpenRA-Based Red Alert 2 Lockstep & Cross-Platform Replay Architecture](https://github.com/themuffinator/nuRA2)
- [PlayingTux — OpenRA Playtest 20261011 Coverage (Oct 11, 2026)](https://playingtux.com/en/articles/2026/10/openra-playtest-20261011-available/)
- [PPM Forums — OpenRA Map-Scoped Scripting & Trait Modding Trade-Offs (Jun 12, 2026)](https://ppmforums.com/topic-74602/ra2yr-inspired-rts-engine-powered-by-ai/)
