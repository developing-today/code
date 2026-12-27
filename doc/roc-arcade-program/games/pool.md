# Backroom Pool Table (`pool`)

> Canonical per-game specification for `#28437` and `#28315`.

## Metadata

| Field                  | Value                                                                                                                                                                                                                       |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `pool`                                                                                                                                                                                                                      |
| **Title**              | Backroom Pool Table                                                                                                                                                                                                         |
| **Status**             | `implemented-on-main`                                                                                                                                                                                                       |
| **Type**               | `world-furniture`                                                                                                                                                                                                           |
| **Genre / Tags / Era** | Billiards / cue-sports simulation; persistent-world, physics, social, opt-in scored challenge; tabletop                                                                                                                                   |
| **Catalog Issue(s)**   | #28437, #28443 (Spec 2 Super World persistent mini-games)                                                                                                                                                                   |
| **Program Issue(s)**   | #27657, #27684 (Backroom camera + CRT), #28315                                                                                                                                                                              |
| **Code Location**      | `pkgs/id-explorer/super/backroom.mjs (tests: `pkgs/id-explorer/super/backroom.test.mjs`, docs: `pkgs/id-explorer/super/backroom.md`)`                                                                                       |
| **Drive Provenance**   | Launchpad/Super feedback (`1TuxeCX6uve_iTQhUVsXLz2oGrQPeq554mqS75AS3dnc`, lines 81-83) — persistent shared pool table, real physics animation (not teleporting to end state), every shot/reset/player recorded in ID Graph. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                                                                                                                |

## Core Concept

Persistent shared billiards table inside the Super World backroom. Any visitor can line up a shot on the live table; ball positions persist for all users, and every shot, reset, and player identity is recorded. Feedback specifically requires visible step-by-step physics roll-out (not snapping directly to final ball positions) and extracting the simulation into a reusable app rendered natively inside Super.

## Mechanics

- **Aim & Power:** Select cue angle and strike power; release to launch real-time ball-to-ball and cushion collision physics.
- **Persistent Shared State:** Table state persists across all visitors in the primary Super instance; scoreless social play by default, with an opt-in local scored challenge (15 balls, ≤20 shots).
- **History & Reset:** Every shot, player attribution, and rack reset is recorded.

## Features

- **Current Status (`main`):** Present in `pkgs/id-explorer/super/backroom.mjs` (persistent backroom pool, scoreless by default + opt-in challenge).
- **Open Gaps from Feedback:** Confirm/upgrade smooth physics interpolation across full-power hits (no end-state teleporting) and expose the simulation as a standalone `pkgs/id/apps/pool/` app rendered inside Super with full ID Graph shot history.

## Tech & Protocol Contracts

- **`app.toml` Targets:** host-native (see Code Location)
- **Default Surface / Line Mode:** `canvas/web` / `n/a`
- **Web Route / Wasm Bundle:** `/try/super/` / `n/a`
- **Purity & Permissions:** `host-managed` · permissions: `see source`
- **Graph Schema:** `id.pool/v1` (target graph schema: rack state, shot vector, player ID, tick sequence, reset events)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field              | Value / Target                                          |
| ------------------ | ------------------------------------------------------- |
| Table mode         | Persistent, multi-visitor; scoreless default, opt-in local challenge                    |
| Animation          | Continuous physics substep playback (no end-state snap) |
| Persistence target | ID Graph shot/reset history queryable via `id` CLI      |

## UX & Accessibility Rules

- Clear aim line, power gauge, and collision sound cues.
- Non-destructive spectating while another visitor shoots; visible offline/maintenance marker if disconnected.

## Code, Tests & Assets Links

- Source: `pkgs/id-explorer/super/backroom.mjs (tests: `pkgs/id-explorer/super/backroom.test.mjs`, docs: `pkgs/id-explorer/super/backroom.md`)`
- Manifest: no standalone `pkgs/id/apps/<slug>/app.toml` on `main` (see code path above)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
