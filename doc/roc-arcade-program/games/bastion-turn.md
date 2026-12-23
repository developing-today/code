# Bastion Turn (`bastion-turn`)

> Canonical per-game specification for `#28437` and `#28315`.

## Metadata

| Field                  | Value                                                                                                                                             |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `bastion-turn`                                                                                                                                    |
| **Title**              | Bastion Turn                                                                                                                                      |
| **Status**             | `implemented-on-main`                                                                                                                             |
| **Type**               | `game`                                                                                                                                            |
| **Genre / Tags / Era** | Tactical turn-based strategy / grid defense; fog-of-war, deterministic; indie-strategy                                                            |
| **Catalog Issue(s)**   | #28437, #28449 (Set 4), #28454 (Set 9)                                                                                                            |
| **Program Issue(s)**   | #28319 (Modern Indie Strategy, Rule-Mutation & Forensic Deduction)                                                                                |
| **Code Location**      | `pkgs/id/packages/id-bastion-turn/ and pkgs/id/examples/bastion-turn-stdio/`                                                                      |
| **Drive Provenance**   | ROC Arcade Program dossier `02-steam-itch-aptoide-genre-taxonomy.md` & `#28319`. Verified in opt-in native smoke runner (`#28648`, `1cd3985a0a`). |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                                      |

## Core Concept

Turn-based tactical fortress defense built as a reusable pure Roc package (`id-bastion-turn`) with a stdio runner (`bastion-turn-stdio`). Players position defenders, read telegraphed threats, and optimize turn economy to hold the bastion.

## Mechanics

- **Discrete Turns:** Plan unit positioning, attacks, and fortifications each turn with exact previewable consequences.
- **Library-First Separation:** Core simulation lives in `pkgs/id/packages/id-bastion-turn/` for reuse across CLI, web, and multi-host protocol surfaces.

## Features

- **Native Smoke Verified:** Recently wired into the opt-in native smoke runner (PR `#28648` merged on `main` @ `1cd3985a0a`).
- **Promote to `pkgs/id/apps/`:** Target under `#28319` to package full `app.toml` + `web/` adapter alongside the existing stdio runner.

## Tech & Protocol Contracts

- **`app.toml` Targets:** host-native (see Code Location)
- **Default Surface / Line Mode:** `canvas/web` / `n/a`
- **Web Route / Wasm Bundle:** `n/a` / `n/a`
- **Purity & Permissions:** `host-managed` · permissions: `see source`
- **Graph Schema:** `id.bastion-turn/v1` (target graph schema for turn action logs and scenario seeds)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field                | Value / Target                          |
| -------------------- | --------------------------------------- |
| Package location     | `pkgs/id/packages/id-bastion-turn/`     |
| Current runner       | `pkgs/id/examples/bastion-turn-stdio/`  |
| App promotion target | `pkgs/id/apps/bastion-turn/` (`#28319`) |

## UX & Accessibility Rules

- Full terminal/keyboard readability and crisp ASCII tactical board.
- Undo move within active turn before committing end-of-turn.

## Code, Tests & Assets Links

- Source: `pkgs/id/packages/id-bastion-turn/ and pkgs/id/examples/bastion-turn-stdio/`
- Manifest: no standalone `pkgs/id/apps/<slug>/app.toml` on `main` (see code path above)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
