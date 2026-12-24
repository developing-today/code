# Gravity Slalom (`gravity-slalom`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Slingshot a probe through a course of gates using planetary gravity and at most three thrust pulses. Integer physics with wells in fixed order; deterministic and replayable; aim and pulse by clicks or text.

## Metadata

| Field                  | Value                                                                                                                              |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `gravity-slalom`                                                                                                                   |
| **Title**              | Gravity Slalom                                                                                                                     |
| **Status**             | `implemented-on-main`                                                                                                              |
| **Type**               | `game`                                                                                                                             |
| **Genre / Tags / Era** | Orbital physics puzzle / slingshot; integer physics, gravity wells, deterministic; modern-arcade                                   |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5), #28446 (physics contraptions)                                                                              |
| **Program Issue(s)**   | #28315                                                                                                                             |
| **Code Location**      | `pkgs/id/apps/gravity-slalom/`                                                                                                     |
| **Drive Provenance**   | Launchpad/Super feedback (`1TuxeCX6uve_iTQhUVsXLz2oGrQPeq554mqS75AS3dnc`) — exemplar for integer-deterministic replayable physics. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                       |

## Core Concept

Slingshot a space probe through a sequence of course gates using planetary gravity wells and a strict budget of at most three thrust pulses. All physics execute in integer math with gravity wells evaluated in a fixed deterministic order.

## Mechanics

- **Aim & Pulse:** Choose initial launch vector and trigger up to three mid-course thrust pulses by clicking/tapping or entering text commands.
- **Fixed-Order Integer Physics:** Gravity wells accumulate acceleration in deterministic index order using integer arithmetic — zero floating-point drift across CPU/Wasm targets.
- **Win/Loss:** Thread all course gates in sequence; leaving bounds or colliding with a planet ends the attempt.

## Features

- **Cross-Platform Bit-Exact Replays:** Because math is pure integer with fixed well order, the exact same input log reproduces identical trajectories on native Rust/Roc, browser Wasm, and validator nodes.
- **Dual Input Mode:** Pointer clicks and text commands share identical canonical command semantics.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/gravity-slalom` / `web/gravity-slalom-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `time.tick`
- **Graph Schema:** `id.gravity-slalom/v1` (course seed, launch vector, <=3 thrust pulse timestamps/vectors, gate ticks, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field             | Value / Target                            |
| ----------------- | ----------------------------------------- |
| Max thrust pulses | `3` per run                               |
| Math contract     | Integer-only, fixed well evaluation order |
| Purity / perms    | `impure` (`time.tick`)                    |
| Targets           | `roc-world`, `roc-web-wasm`, `roc-stdio`  |

## UX & Accessibility Rules

- Trajectory preview markers that honor the exact integer integrator.
- Color-distinct gate ordering indicators and keyboard/text aim input for accessibility.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/gravity-slalom/`
- Manifest: `pkgs/id/apps/gravity-slalom/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
