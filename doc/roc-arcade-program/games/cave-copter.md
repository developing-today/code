# Cave Copter (`cave-copter`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Fly a one-button copter through a narrowing seeded cave. X toggles the engine: climb while it runs, fall while it is off. Touch rock and the flight ends; reach 240 columns to win.

## Metadata

| Field                  | Value                                                                                           |
| ---------------------- | ----------------------------------------------------------------------------------------------- |
| **Slug**               | `cave-copter`                                                                                   |
| **Title**              | Cave Copter                                                                                     |
| **Status**             | `implemented-on-main`                                                                           |
| **Type**               | `game`                                                                                          |
| **Genre / Tags / Era** | One-button arcade flyer / precision runner; procedural cave, seeded, high-score; classic-arcade |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5), #28438                                                                  |
| **Program Issue(s)**   | #28315, #26109 (deduplicated open tracking issue)                                               |
| **Code Location**      | `pkgs/id/apps/cave-copter/`                                                                     |
| **Drive Provenance**   | Baseline Super/warehouse spec & Launchpad feedback (`#26109`).                                  |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                    |

## Core Concept

Fly a one-button helicopter through a narrowing, procedurally seeded cavern. Toggle the engine with a single input (`X`): climb while thrust is engaged, fall under gravity while it is off. Any rock contact ends the flight; surviving all 240 columns wins the run.

## Mechanics

- **Single-Button Control:** `X` (or tap/space) toggles engine thrust on/off.
- **Procedural Cave:** Deterministic narrowing tunnel generated from the run seed; rock walls tighten as column count approaches 240.
- **Win/Loss:** Collide with ceiling/floor/obstacle rock -> instant crash; reach column 240 -> victory.

## Features

- **Pure Seeded Replayability:** Same seed yields identical cave geometry, enabling fair daily challenges and ghost comparisons.
- **Multi-Surface Support:** `roc-world`, `roc-web-wasm`, and `roc-stdio` line mode.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/cave-copter` / `web/cave-copter-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `time.tick`
- **Graph Schema:** `id.cave-copter/v1` (seed, toggle tick bitmask/events, distance column, validator ID, offline flag)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                                              |
| -------------- | ----------------------------------------------------------- |
| Goal distance  | `240` columns to win                                        |
| Control inputs | 1 toggle button (`X` / Space / touch)                       |
| Purity / perms | `impure` (`time.tick` only)                                 |
| Replay size    | Compact toggle-tick log (tens to hundreds of bytes per run) |

## UX & Accessibility Rules

- Zero-latency single-button responsiveness on mobile touch and keyboard.
- Clear ASCII/text cave rendering in `roc-stdio` with unmistakable rock vs air contrast.
- Instant restart binding and honest death-coordinate feedback.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/cave-copter/`
- Manifest: `pkgs/id/apps/cave-copter/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
