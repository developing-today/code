# Tower Shift (`tower-shift`)

> Canonical per-game specification for `#28437` and `#28315`.

## Metadata

| Field                  | Value                                                                             |
| ---------------------- | --------------------------------------------------------------------------------- |
| **Slug**               | `tower-shift`                                                                     |
| **Title**              | Tower Shift                                                                       |
| **Status**             | `implemented-on-main`                                                             |
| **Type**               | `game`                                                                            |
| **Genre / Tags / Era** | Puzzle / spatial tower-shifting strategy; turn-based, deterministic; modern-indie |
| **Catalog Issue(s)**   | #28437, #28449 (Set 4), #28454 (Set 9)                                            |
| **Program Issue(s)**   | #28315                                                                            |
| **Code Location**      | `pkgs/id/packages/id-tower-shift/ and pkgs/id/examples/tower-shift-stdio/`        |
| **Drive Provenance**   | ROC Arcade Program census & `pkgs/id/packages/id-tower-shift/`.                   |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)      |

## Core Concept

Spatial puzzle/strategy title implemented as a pure Roc library (`id-tower-shift`) paired with a stdio front-end (`tower-shift-stdio`). Manipulate shifting tower layers and routes under deterministic rules to solve compact tactical puzzles.

## Mechanics

- **Shift & Route:** Reorder or slide tower segments to open valid traversal paths and align objectives.
- **Pure Deterministic Core:** All rules reside in `id-tower-shift`, keeping rendering decoupled from simulation.

## Features

- **Stdio Baseline:** Runs headless via `pkgs/id/examples/tower-shift-stdio/`.
- **Promotion Target:** Add `pkgs/id/apps/tower-shift/` manifest + WASM web adapter + cabinet icon in a follow-up wave.

## Tech & Protocol Contracts

- **`app.toml` Targets:** host-native (see Code Location)
- **Default Surface / Line Mode:** `canvas/web` / `n/a`
- **Web Route / Wasm Bundle:** `n/a` / `n/a`
- **Purity & Permissions:** `host-managed` · permissions: `see source`
- **Graph Schema:** `id.tower-shift/v1` (target schema for puzzle move transcripts and validator IDs)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field                | Value / Target                        |
| -------------------- | ------------------------------------- |
| Package location     | `pkgs/id/packages/id-tower-shift/`    |
| Current runner       | `pkgs/id/examples/tower-shift-stdio/` |
| App promotion target | `pkgs/id/apps/tower-shift/`           |

## UX & Accessibility Rules

- Terminal-first ASCII layout with clear layer indicators.
- Unlimited step undo and zero timing pressure.

## Code, Tests & Assets Links

- Source: `pkgs/id/packages/id-tower-shift/ and pkgs/id/examples/tower-shift-stdio/`
- Manifest: no standalone `pkgs/id/apps/<slug>/app.toml` on `main` (see code path above)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
