# Abyss Ledger (`abyss-ledger`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Persistent roguelike with run history ledger, death ghosts, classes, inventory/equipment, NPCs, quests, multi-phase bosses, and ascension meta-progression.

## Metadata

| Field                  | Value                                                                                       |
| ---------------------- | ------------------------------------------------------------------------------------------- |
| **Slug**               | `abyss-ledger`                                                                              |
| **Title**              | Abyss Ledger                                                                                |
| **Status**             | `branch-ci-gated`                                                                           |
| **Type**               | `game`                                                                                      |
| **Genre / Tags / Era** | Persistent roguelike / dungeon crawler; death-ghosts, classes, bosses, ascension; roguelike |
| **Catalog Issue(s)**   | #28437, #28445 (Set 1 roguelikes), #28453 (Set 8 traditional roguelikes)                    |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)             |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/abyss-ledger/` (CI-gated awaiting Roc CI)`              |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`), `id-roguelike` + `id-rpg-core` shared kits.         |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                |

## Core Concept

Persistent roguelike anchored by an immutable run-history ledger. Choose character classes, manage inventory and equipment, talk to NPCs, complete quests, fight multi-phase bosses, climb ascension tiers, and encounter death ghosts left by prior runs.

## Mechanics

- **Classes & Gear:** Multiple archetypes with equipment slots and stat synergies via `id-rpg-core`.
- **Run Ledger & Death Ghosts:** Every fallen adventurer is logged in `id-roguelike` `RunHistory`, spawning deterministic echoes on future descents.
- **Multi-Phase Bosses & Ascension:** Escalating difficulty modifiers unlocked across successive clears.

## Features

- **Shared Kits:** `id-roguelike`, `id-rpg-core` (146/146 Roc tests passing on producer branch).
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/abyss-ledger` / `web/abyss-ledger-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.abyss-ledger/v1` (seed, class, turn log, inventory snapshots, death ghost coords, ascension level, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Purity / perms | `pure` (`graph`, `graph.read`)           |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route          | `/abyss-ledger`                          |

## UX & Accessibility Rules

- Full ASCII/line-mode ledger browsing and clear HP/status/phase telegraphs.
- Confirm irreversible abandonment or destructive gear discard.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/abyss-ledger/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/abyss-ledger/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
