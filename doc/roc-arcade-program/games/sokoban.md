# Sokoban Episodes (`sokoban`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Warehouse box-pushing puzzle: push every crate onto a goal across seven episodes, with undo, move and push counters, a corner deadlock warning and per-episode best scores.

## Metadata

| Field                  | Value                                                                                                                   |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `sokoban`                                                                                                               |
| **Title**              | Sokoban Episodes                                                                                                        |
| **Status**             | `implemented-on-main`                                                                                                   |
| **Type**               | `game`                                                                                                                  |
| **Genre / Tags / Era** | Warehouse box-pushing puzzle; turn-based, undo, deadlock-detection, pure; classic-arcade                                |
| **Catalog Issue(s)**   | #28437, #28449 (Set 4), #28438                                                                                          |
| **Program Issue(s)**   | #28315                                                                                                                  |
| **Code Location**      | `pkgs/id/apps/sokoban/`                                                                                                 |
| **Drive Provenance**   | Raw games & genres essay (`1CugsgkniYeoTeDmWuqjV7NqkcL75WQd9_AMtB0ymr1g`) — foundational warehouse/grid puzzle lineage. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                            |

## Core Concept

Pure warehouse box-pushing puzzle spanning seven handcrafted episodes. Push every crate onto a target goal square without wedging crates into irrecoverable corners, tracking optimal move and push counts with full undo history and per-episode best scores.

## Mechanics

- **Movement & Push:** Four-way cardinal movement; walking into a crate pushes it one tile if the destination is empty.
- **Deadlock Warning:** Automatic corner deadlock detection flags unwinnable crate positions immediately.
- **Undo Stack:** Step-by-step undo reverses moves and pushes cleanly without corrupting best-score tracking.

## Features

- **Seven Episodes:** Progressive difficulty curve with per-episode personal best move/push counters.
- **Zero Impure Permissions:** `purity = "pure"`, `permissions = []` — ideal benchmark for pure validator verification and fast headless replay.
- **Multi-Surface:** `roc-world`, `roc-web-wasm`, `roc-stdio`.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/sokoban` / `web/sokoban-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `[]` (none)
- **Graph Schema:** `id.sokoban/v1` (episode index, directional move string, move count, push count, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field           | Value / Target                   |
| --------------- | -------------------------------- |
| Episodes        | `7` handcrafted levels           |
| Permissions     | `[]` (100% pure)                 |
| Tracked metrics | Moves, pushes, per-episode bests |

## UX & Accessibility Rules

- Distinct visual shape + color for crates-off-goal vs crates-on-goal (colorblind safe).
- Non-destructive undo and episode reset confirmation.
- Keyboard arrow/WASD + touch D-pad + crisp ASCII grid on `roc-stdio`.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/sokoban/`
- Manifest: `pkgs/id/apps/sokoban/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
