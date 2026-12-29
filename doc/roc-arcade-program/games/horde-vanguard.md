# Horde Vanguard (`horde-vanguard`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Bullet-heaven arena survivors-like with auto-attacking weapon builds, evolutions, waves, and meta-progression.

## Metadata

| Field                  | Value                                                                                                      |
| ---------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Slug**               | `horde-vanguard`                                                                                           |
| **Title**              | Horde Vanguard                                                                                             |
| **Status**             | `branch-ci-gated`                                                                                          |
| **Type**               | `game`                                                                                                     |
| **Genre / Tags / Era** | Bullet-heaven / survivors-like arena; auto-attack, evolutions, waves, meta-progression; roguelike          |
| **Catalog Issue(s)**   | #28437, #28445 (Set 1 bullet-heaven/roguelikes)                                                            |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`), #26111                    |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/horde-vanguard/` (CI-gated awaiting Roc CI)`                           |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`) & raw games essay (`1CugsgkniYeoTeDmWuqjV7NqkcL75WQd9_AMtB0ymr1g`). |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                               |

## Core Concept

Bullet-heaven arena survivors-like where movement and build drafting dominate. Weapons fire automatically on cooldowns as waves escalate; pair complementary upgrades to trigger weapon evolutions and invest in persistent meta-progression.

## Mechanics

- **Auto-Attack Builds:** Draft weapons and passives on level-up; unlock evolved super-weapons when prerequisites align.
- **Escalating Waves:** Dense deterministic enemy waves testing positioning, magnet pickup timing, and crowd control.
- **Meta-Progression:** Persisted upgrades and unlocked builds across runs via ID Graph.

## Features

- **Pure Deterministic Waves:** `purity = "pure"` allows verifiable survival-time leaderboards.
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/horde-vanguard` / `web/horde-vanguard-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.horde-vanguard/v1` (seed, draft choices, movement ticks, wave reached, kills, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Purity / perms | `pure` (`graph`, `graph.read`)           |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route          | `/horde-vanguard`                        |

## UX & Accessibility Rules

- High-contrast player vs projectile vs enemy visual hierarchy even at peak wave density.
- Auto-pause cleanly during level-up draft cards; keyboard 1/2/3 + touch select.

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/horde-vanguard/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/horde-vanguard/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
