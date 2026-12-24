# Sand Factory (`sand-factory`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Falling-sand physics, cellular reactions, conveyor logistics, factory contracts, and shareable ID-graph blueprints.

## Metadata

| Field                  | Value                                                                                                      |
| ---------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Slug**               | `sand-factory`                                                                                             |
| **Title**              | Sand Factory                                                                                               |
| **Status**             | `branch-ci-gated`                                                                                          |
| **Type**               | `game`                                                                                                     |
| **Genre / Tags / Era** | Falling-sand physics / factory automation; cellular-automata, conveyors, blueprints; sandbox               |
| **Catalog Issue(s)**   | #28437, #28445 (Set 1 falling-sand/cellular automata), #28446 (Set 2 factory/automation)                   |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)                            |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/sand-factory/` (CI-gated awaiting Roc CI)`                             |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`) & raw games essay (`1CugsgkniYeoTeDmWuqjV7NqkcL75WQd9_AMtB0ymr1g`). |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                               |

## Core Concept

Hybrid falling-sand physics simulator and factory logistics game combining cellular material reactions, conveyor belts, production contracts, and shareable ID-Graph blueprints.

## Mechanics

- **Cellular Reactions:** Granular particles, liquids, gases, and thermal/chemical interactions update deterministically per tick.
- **Conveyor Logistics & Contracts:** Route processed elements via conveyors/gates to fulfill target output contracts.
- **Shareable Blueprints:** Serialize factory layouts as immutable ID Graph objects shareable across peers.

## Features

- **Deterministic Cellular Grid:** Reproducible reaction chains across native/Wasm clients.
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/sand-factory` / `web/sand-factory-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.sand-factory/v1` (grid dimensions, seed, material palette, blueprint graph ID, contract metrics, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Purity / perms | `pure` (`graph`, `graph.read`)           |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route          | `/sand-factory`                          |

## UX & Accessibility Rules

- Material legend with both distinct glyph/pattern and color (colorblind safe).
- Pause/step/clear controls with undo for accidental wipes.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/sand-factory/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/sand-factory/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
