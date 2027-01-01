# Mirror Vault (`mirror-vault`)

> Canonical per-game specification for `#28437` and `#28454`.

> **Manifest Description:** Deterministic laser-mirror spatial deduction puzzle with beam splitters, chromatic prisms, color filters, hazard mines, cycle-safe ray-casting, par/star scoring, and multi-attempt replay overlay.

## Metadata

| Field                  | Value                                                                                               |
| ---------------------- | --------------------------------------------------------------------------------------------------- |
| **Slug**               | `mirror-vault`                                                                                      |
| **Title**              | Mirror Vault                                                                                        |
| **Status**             | `implemented`                                                                                       |
| **Type**               | `game`                                                                                              |
| **Genre / Tags / Era** | Spatial deduction puzzle / optics; logic, optics, replay-overlay, deterministic, pure; modern-indie |
| **Catalog Issue(s)**   | #28437, #28454 (Laser-Mirror Spatial Deduction Puzzle)                                              |
| **Code Location**      | `pkgs/id/apps/mirror-vault/`                                                                        |
| **Last Verified**      | `2026-12-31`                                                                                        |

## Core Concept

Navigate a `9 x 7` optical vault grid, place/rotate/reclaim `/` and `\` mirrors from a limited inventory within a step budget, and fire directional colored laser emitters so that every vault receptor is energized simultaneously without detonating any hazard mine.

## Mechanics

- **8 Progressive Vault Chambers:** First Reflection, Minefield Corner, Twin Vault, Chromatic Shift, Spectral Filter, Crossfire Mines, Dual Emitters, and Grand Prism Vault.
- **Optical Elements:** Directional colored emitters (`Red`, `Cyan`, `Gold`), player-placed `/` and `\` mirrors, fixed half-silvered beam splitters (`%` and `$`), chromatic prisms (`P`), color filters (`F`), solid blockers (`#`), hazard mines (`!`), and color-matched vault receptors (`R`/`C`/`G` -> `*`).
- **Cycle-Safe Ray-Casting:** Worklist ray tracer records visited `(x, y, dir, color)` states with a hard step cap (`512`) so mirrored loops terminate cleanly and report `cycle_detected`.
- **Step-Budget & Par/Star Scoring:** Each chamber enforces a step budget and mirror budget, awarding 1–3 stars (3 stars for clearing within `par_steps` and `par_mirrors`) plus efficiency bonuses. Best scores and per-chamber star records persist across retries.
- **Seeded Symmetry Variants:** Any seed `0..999_999` deterministically transforms chamber orientation (horizontal/vertical flip or 180-degree rotation) and color palette while preserving 100% solvability.
- **Multi-Attempt Replay Overlay:** Every attempt records `{tick, x, y, state}` frames and failure markers (`mine_hit`, `budget_exhausted`) in canonical `id.replay-overlay/v1` JSON via `pkgs/id/packages/id-replay-overlay/`.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface / Line Mode:** `text` / `true`
- **Web Route / Wasm Bundle:** `/mirror-vault` / `web/mirror-vault-web.wasm`
- **Purity & Permissions:** `pure` · `permissions = []` (`wants = |_m| "{}"`)
- **Snapshot Format:** `MV1:<seed>:<count>:<tape>` with strict canonical decimal validation, replay verification, and fail-closed fallback to `init(0)`.
- **Records Schema:** Single JSON object with `app_id`, telemetry, `replay_overlay` (`id.replay-overlay/v1`), and `app_result`.

## Numeric Values & Tuning Targets

| Field          | Value / Target                                                                                                          |
| -------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Grid           | `9 x 7` cells                                                                                                           |
| Chambers       | `8` handcrafted chambers (up to `24` stars total)                                                                       |
| Max Ray Steps  | `512` (plus exact `(x, y, dir, color)` cycle detection)                                                                 |
| Purity / perms | `pure` (`[]`)                                                                                                           |
| Targets        | All 8 hosts (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) |
| Route          | `/mirror-vault`                                                                                                         |

## Code, Tests & Assets Links

- Source: [`pkgs/id/apps/mirror-vault/game/Game.roc`](../../../pkgs/id/apps/mirror-vault/game/Game.roc)
- Manifest: [`pkgs/id/apps/mirror-vault/app.toml`](../../../pkgs/id/apps/mirror-vault/app.toml)
- App README: [`pkgs/id/apps/mirror-vault/README.md`](../../../pkgs/id/apps/mirror-vault/README.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
