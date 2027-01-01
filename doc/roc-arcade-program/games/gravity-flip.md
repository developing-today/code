# Gravity Flip (`gravity-flip`)

> Canonical per-game specification for `#28437` and `#28450`.

> **Manifest Description:** VVVVVV-inspired polarity-flipping precision platformer across 8 linked rooms with spikes, conveyors, moving platforms, mid-air gravity lines, checkpoints, shiny trinkets, and a persistent death-ghost replay overlay.

## Metadata

| Field                  | Value                                                                                                     |
| ---------------------- | --------------------------------------------------------------------------------------------------------- |
| **Slug**               | `gravity-flip`                                                                                            |
| **Title**              | Gravity Flip                                                                                              |
| **Status**             | `implemented`                                                                                             |
| **Type**               | `game`                                                                                                    |
| **Genre / Tags / Era** | Precision platformer / polarity-flip; gravity, conveyors, moving platforms, replay-overlay; modern-arcade |
| **Catalog Issue(s)**   | #28437, #28450                                                                                            |
| **Code Location**      | `pkgs/id/apps/gravity-flip/`                                                                              |
| **Last Verified**      | `2026-12-31`                                                                                              |

## Core Concept

Navigate 8 linked single-screen rooms (`24 x 10` integer grid each) without a jump button. The player can only invert gravity polarity between Down (`+1`) and Up (`-1`) when grounded on a solid surface, or automatically in mid-air by crossing gravity lines (`~`). Spikes kill on contact, logging each failed life into a persistent `id.replay-overlay/v1` death-ghost stack and respawning the player at the active checkpoint while preserving collected trinkets.

## Mechanics

- **Grounded Polarity Flip Only:** `flip` reverses gravity only when supported by `#`, `<`, `>`, or `=`; mid-air flips are refused.
- **Mid-Air Gravity Lines (`~`):** Crossing a `~` beam automatically inverts polarity with a 1-tick entry cooldown.
- **Conveyors (`<`, `>`) & Moving Platforms (`=`):** Conveyors carry grounded players horizontally; moving platforms oscillate along deterministic seed-phased triangle waves and carry grounded riders.
- **8 Linked Rooms:** Polarity Lab, Conveyor Shaft, Flip-Line Chasm, Shuttle Bay, Sawtooth Corridor, Counter-Flow, Pendulum Vault, and Polarity Core (ending at Goal Beacon `G`).
- **Checkpoints (`C`) & Shiny Trinkets (`*`):** 1 collectible trinket per room (`+250` pts each, persisted across deaths); checkpoints update room, position, and respawn polarity.
- **Persistent Death-Ghost Stack (`id.replay-overlay/v1`):** Every spike death and full clear is archived into `Overlay.Timeline` with `attemptId`, `playerId`, `label`, `seed`, `frames: [{tick,x,y,state}]`, and `outcome` (`cleared` or `failed` with death marker coordinates and cause).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface / Line Mode:** `text` / `true`
- **Web Route / Wasm Bundle:** `/gravity-flip` / `web/gravity-flip-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `[]` (`wants = |_m| "{}"`)
- **Snapshot Format:** `GF1:<base_seed>:<count>:<tape>` with strict replay-verified tamper/malformed rejection falling back to `init(0)`.
- **Records Schema:** Pure JSON object containing `app_id`, run/best metrics, `replay_overlay` (`id.replay-overlay/v1`), and `app_result`.

## Numeric Values & Tuning Targets

| Field                | Value / Target                         |
| -------------------- | -------------------------------------- |
| Rooms                | `8` linked rooms (`24 x 10` grid each) |
| Collectible Trinkets | `8` (`1` per room, `+250` pts each)    |
| Room Clear Bonus     | `+100` pts per room                    |
| Victory Bonus        | `+500` + tick/death efficiency bonus   |
| Command Tape Cap     | `4096` canonical commands              |
| Purity / Perms       | `pure` (`[]`)                          |

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/gravity-flip/`
- Manifest: `pkgs/id/apps/gravity-flip/app.toml`
- Game Logic & Tests: `pkgs/id/apps/gravity-flip/game/Game.roc` (29 inline `expect` tests)
- README: `pkgs/id/apps/gravity-flip/README.md`
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
