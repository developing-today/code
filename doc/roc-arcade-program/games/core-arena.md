# Core Arena (`core-arena`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Programmable Bot-Wars & Network Intrusion Arena with a deterministic tick VM and simultaneous multi-bot battle replay.

## Metadata

| Field                  | Value                                                                                                      |
| ---------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Slug**               | `core-arena`                                                                                               |
| **Title**              | Core Arena                                                                                                 |
| **Status**             | `branch-ci-gated`                                                                                          |
| **Type**               | `game`                                                                                                     |
| **Genre / Tags / Era** | Programmable bot-wars / hacking sim; tick-VM, multi-bot-replay, deterministic; programming-sim             |
| **Catalog Issue(s)**   | #28437, #28452 (Set 7 programming/bot wars/fantasy consoles)                                               |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)                            |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/core-arena/` (CI-gated awaiting Roc CI)`                               |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`) & raw games essay (`1CugsgkniYeoTeDmWuqjV7NqkcL75WQd9_AMtB0ymr1g`). |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                               |

## Core Concept

Programmable Bot-Wars & Network Intrusion Arena featuring a deterministic tick VM and simultaneous multi-bot battle replay. Players author autonomous combat/intrusion scripts and pit them against rivals in verifiable matches.

## Mechanics

- **Deterministic Tick VM:** Fixed instruction budget per tick eliminates non-deterministic timing attacks.
- **Network Intrusion & Bot Wars:** Scan, shield, patch, and exploit rival nodes inside the arena topology.
- **Multi-Bot Replay:** Scrub and overlay competing bot execution traces tick by tick.

## Features

- **Zero External Runtime Risk:** Pure Roc sandboxed VM (`purity = "pure"`).
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/core-arena` / `web/core-arena-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.core-arena/v1` (bot program hashes, seed, battle trace, winner, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Purity / perms | `pure` (`graph`, `graph.read`)           |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route          | `/core-arena`                            |

## UX & Accessibility Rules

- Side-by-side bot code editor + tick trace log in readable monospace layout.
- Step/pause/play speed controls for analyzing winning exploits.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/core-arena/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/core-arena/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
