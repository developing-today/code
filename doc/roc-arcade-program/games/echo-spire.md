# Echo Spire (`echo-spire`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Climb twelve deterministic precision hazard rooms and replay every attempt simultaneously with the multi-ghost overlay.

## Metadata

| Field                  | Value                                                                                                                                                   |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `echo-spire`                                                                                                                                            |
| **Title**              | Echo Spire                                                                                                                                              |
| **Status**             | `branch-ci-gated`                                                                                                                                       |
| **Type**               | `game`                                                                                                                                                  |
| **Genre / Tags / Era** | Precision platformer / hazard climber; multi-ghost-replay, deterministic, pure; modern-indie                                                            |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5), #28438 (multi-replay overlay showcase)                                                                                          |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)                                                                         |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/echo-spire/` (CI-gated awaiting Roc CI)`                                                                            |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`doc/roc-arcade-program/STATUS.md`, `4d1264a9`) & `doc/roc-arcade-program/research/02-steam-itch-aptoide-genre-taxonomy.md`. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                                            |

## Core Concept

Climb twelve deterministic precision hazard rooms and replay every prior attempt simultaneously using the universal Multi-Replay Overlay (`id-replay-overlay`). Every jump, death, and room clear leaves a ghost echo inside the spire.

## Mechanics

- **12 Hazard Rooms:** Tight precision timing across spikes, moving platforms, and checkpoints.
- **Simultaneous Multi-Ghost Overlay:** Every previous run plays back alongside the active run with distinct opacity/tint per attempt.
- **Pure Deterministic Simulation:** `purity = "pure"` with `graph` / `graph.read` permissions for saving and fetching run ghosts.

## Features

- **Shared Kits:** Built on `id-replay-overlay` + universal JS multi-replay overlay (`test/replay-*.test.mjs` 28/28 PASS on branch).
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`); awaits Roc CI compilation check before merging to `main`.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/echo-spire` / `web/echo-spire-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.echo-spire/v1` (room index, input transcript, deaths, clear tick, ghost overlay metadata, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Rooms          | `12` deterministic hazard rooms          |
| Purity / perms | `pure` (`graph`, `graph.read`)           |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route          | `/echo-spire`                            |

## UX & Accessibility Rules

- Ghost toggle/opacity slider so active player silhouette always stays highest contrast.
- Zero-latency instant room restart and accessible keyboard controls.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/echo-spire/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/echo-spire/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
