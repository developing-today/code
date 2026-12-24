# Street Brawler (`street-brawler`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Classic arcade 2.5D beat-'em-up with combos, parries, pickups, 3 fighters, boss duels, and replay overlays.

## Metadata

| Field                  | Value                                                                                         |
| ---------------------- | --------------------------------------------------------------------------------------------- |
| **Slug**               | `street-brawler`                                                                              |
| **Title**              | Street Brawler                                                                                |
| **Status**             | `branch-ci-gated`                                                                             |
| **Type**               | `game`                                                                                        |
| **Genre / Tags / Era** | 2.5D beat-'em-up / arcade action; combos, parries, pickups, boss-duels; modern-arcade-revival |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5 arcade revival/fighting/action)                                         |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)               |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/street-brawler/` (CI-gated awaiting Roc CI)`              |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`).                                                       |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                  |

## Core Concept

Classic arcade 2.5D belt-scrolling beat-'em-up featuring three playable fighters, chained combo systems, timed parries, street pickups, boss duels, and frame-accurate replay overlays.

## Mechanics

- **Combat Depth:** Light/heavy combos, dodge/jump, timed parry stun windows, and pickup weapons/healing.
- **Three Fighters:** Distinct speed, reach, and special attack profiles.
- **Boss Duels:** Multi-pattern stage bosses with telegraphed wind-ups.

## Features

- **Replay Overlay:** Supports frame-level input verification and replay comparisons.
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/street-brawler` / `web/street-brawler-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.street-brawler/v1` (fighter ID, seed, input frame stream, combo/score summary, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field             | Value / Target                           |
| ----------------- | ---------------------------------------- |
| Playable fighters | `3`                                      |
| Purity / perms    | `pure` (`graph`, `graph.read`)           |
| Targets           | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route             | `/street-brawler`                        |

## UX & Accessibility Rules

- Generous parry feedback cue (visual flash + audio chime + text marker).
- Responsive virtual arcade stick/buttons on Android Launchpad.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/street-brawler/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/street-brawler/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
