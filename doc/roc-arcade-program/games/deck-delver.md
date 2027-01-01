# Deck Delver (`deck-delver`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Roguelike deckbuilder with branching 8-floor spire map, combo multipliers, relics, telegraphed enemy intents, shop economy, multi-phase bosses, and persistent run history.

## Metadata

| Field                  | Value                                                                                      |
| ---------------------- | ------------------------------------------------------------------------------------------ |
| **Slug**               | `deck-delver`                                                                              |
| **Title**              | Deck Delver                                                                                |
| **Status**             | `branch-ci-gated`                                                                          |
| **Type**               | `game`                                                                                     |
| **Genre / Tags / Era** | Roguelike deckbuilder; branching-map, relics, telegraphed-intents, shop-economy; roguelike |
| **Catalog Issue(s)**   | #28437, #28445 (Set 1 roguelikes), #28454 (Set 9 indie strategy)                           |
| **Program Issue(s)**   | #28315 (Wave 4 featured title on `feat/roc-arcade-census-and-platform-upgrade`)            |
| **Code Location**      | `Branch `55089d57d0`: `pkgs/id/apps/deck-delver/` (CI-gated awaiting Roc CI)`              |
| **Drive Provenance**   | ROC Arcade Program Wave 4 (`4d1264a9`), `id-roguelike` + `id-economy` kits.                |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)               |

## Core Concept

Roguelike deckbuilder across a branching 8-floor spire map featuring combo multipliers, relics, telegraphed enemy intents, shop economy, multi-phase bosses, and persistent run history.

## Mechanics

- **8-Floor Branching Spire:** Choose combat, elite, shop, rest, or event nodes along the seeded DAG map.
- **Telegraphed Enemy Intents:** Exact incoming damage/block/debuff icons displayed before ending turn.
- **Combos, Relics & Shop:** Synergize card sequencing multipliers with relic triggers and spend gold carefully between floors.

## Features

- **Shared Kits:** Reuses `id-roguelike` run history and `id-economy` shop primitives.
- **CI-Gated Status:** Source resides on `feat/roc-arcade-census-and-platform-upgrade` (`55089d57d0`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/deck-delver` / `web/deck-delver-web.wasm`
- **Purity & Permissions:** `pure` · permissions: `graph`, `graph.read`
- **Graph Schema:** `id.deck-delver/v1` (seed, floor map choices, card/turn transcript, final deck/relics, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Spire depth    | `8` branching floors                     |
| Purity / perms | `pure` (`graph`, `graph.read`)           |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Route          | `/deck-delver`                           |

## UX & Accessibility Rules

- Full text descriptions of every card, relic, and intent icon for screen readers and `roc-stdio`.
- Explicit energy counter and end-turn confirmation if unused energy remains (optional toggle).

## Code, Tests & Assets Links

- Source: `Branch `55089d57d0`: `pkgs/id/apps/deck-delver/` (CI-gated awaiting Roc CI)`
- Manifest: `pkgs/id/apps/deck-delver/app.toml` (on branch `55089d57d0`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)

## Living Roc Host ABI Cross-Reference

Deck Delver targets the `roc-world`, `roc-web-wasm`, and `roc-stdio` host platforms under `pkgs/id/`, which implement the living Roc host ABI contracts audited at `2bb4e15ef853`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
