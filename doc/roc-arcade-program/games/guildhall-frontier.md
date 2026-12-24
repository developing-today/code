# Guildhall Frontier (`guildhall-frontier`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Online multiplayer sandbox RPG with safe atomic escrow trades, multi-currency auction house, quest DAGs, boss/duel/team combat, guilds, and multi-channel chat.

## Metadata

| Field                  | Value                                                                                           |
| ---------------------- | ----------------------------------------------------------------------------------------------- |
| **Slug**               | `guildhall-frontier`                                                                            |
| **Title**              | Guildhall Frontier                                                                              |
| **Status**             | `branch-ci-gated`                                                                               |
| **Type**               | `game`                                                                                          |
| **Genre / Tags / Era** | Online multiplayer sandbox RPG; escrow-trade, auction-house, guilds, quest-DAG, chat; mmo       |
| **Catalog Issue(s)**   | #28437, #28448 (Set 3 MMOs/virtual worlds), #28455 (Set 10 competitive/UGC)                     |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)                 |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/guildhall-frontier/` (CI-gated awaiting Roc CI)`            |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`), `id-economy` + `id-social` + `id-rpg-core` shared kits. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                    |

## Core Concept

Online multiplayer sandbox RPG showcasing safe atomic escrow trades, a multi-currency auction house, branching quest DAGs, boss/duel/team combat, guilds, and multi-channel chat inside a single Roc application.

## Mechanics

- **Atomic Escrow Trade:** Two-phase lock-and-confirm player trading prevents bait-and-switch scams.
- **Multi-Currency Auction House:** Listings, bids, buyouts, expiration, and settlement powered by `id-economy`.
- **Social & Combat:** Guilds, multi-channel chat (`chat.say`), quest DAGs, PvE bosses, duels, and team skirmishes.

## Features

- **Impure Social Permissions:** Declares `players`, `graph`, `graph.read`, `chat.say`.
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/guildhall-frontier` / `web/guildhall-frontier-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `players`, `graph`, `graph.read`, `chat.say`
- **Graph Schema:** `id.guildhall-frontier/v1` (trade escrow receipts, auction events, guild membership, quest DAG nodes, chat channel IDs)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                                          |
| -------------- | ------------------------------------------------------- |
| Purity / perms | `impure` (`players`, `graph`, `graph.read`, `chat.say`) |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio`                |
| Route          | `/guildhall-frontier`                                   |

## UX & Accessibility Rules

- Explicit double-confirm on high-value escrow trades and auction buyouts.
- Clear separation of global, guild, party, and trade chat channels.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/guildhall-frontier/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/guildhall-frontier/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
