# Rain Diver (`rain-diver`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Dive through a flooded clock tower and ride updrafts through the grates.

## Metadata

| Field                  | Value                                                                                   |
| ---------------------- | --------------------------------------------------------------------------------------- |
| **Slug**               | `rain-diver`                                                                            |
| **Title**              | Rain Diver                                                                              |
| **Status**             | `implemented-on-main`                                                                   |
| **Type**               | `game`                                                                                  |
| **Genre / Tags / Era** | Arcade precision diver / vertical action; updrafts, clock tower, hazards; modern-arcade |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5), #28438                                                          |
| **Program Issue(s)**   | #28315                                                                                  |
| **Code Location**      | `pkgs/id/apps/rain-diver/`                                                              |
| **Drive Provenance**   | ROC Arcade Program census (`doc/roc-arcade-program/CENSUS.md`).                         |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)            |

## Core Concept

Dive downward through a flooded clock tower, steering through narrow grates while riding rising thermal/water updrafts to control descent velocity and avoid hazards.

## Mechanics

- **Descent & Updrafts:** Balance gravitational dive against periodic updraft columns rising through grates.
- **Clock-Tower Timing:** Navigate rotating/shifting grate openings aligned to rhythmic ticks.
- **Scoring:** Depth progressed, clean grate passes, and completion time.

## Features

- **Deterministic Tick Loop:** Uses `time.tick` only; reproducible across `roc-world`, `roc-web-wasm`, and `roc-stdio`.
- **Atmospheric Identity:** Fits the rainy sky/skylight mood of the Super World warehouse (`doc/super/`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/rain-diver` / `web/rain-diver-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `time.tick`
- **Graph Schema:** `id.rain-diver/v1` (seed, tick-indexed steering inputs, depth/time, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                               |
| -------------- | -------------------------------------------- |
| Purity / perms | `impure` (`time.tick`)                       |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio`     |
| Surface        | Text / line mode + Web adapter `/rain-diver` |

## UX & Accessibility Rules

- Clear visual/text telegraphing of updraft columns vs solid grates.
- Responsive touch left/right zones on mobile.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/rain-diver/`
- Manifest: `pkgs/id/apps/rain-diver/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
