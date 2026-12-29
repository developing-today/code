# Loomdeep (`loomdeep`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Program a colony on a shared memory ring. Outcode a rival in the arena or build a deep settlement through years of winters.

## Metadata

| Field                  | Value                                                                                                                          |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| **Slug**               | `loomdeep`                                                                                                                     |
| **Title**              | Loomdeep                                                                                                                       |
| **Status**             | `implemented-on-main`                                                                                                          |
| **Type**               | `game`                                                                                                                         |
| **Genre / Tags / Era** | Programming game / colony sim; shared-memory-ring, bot-coding, survival-winters; programming-sim                               |
| **Catalog Issue(s)**   | #28437, #28446 (Set 2 colony/automation), #28452 (Set 7 programming/bot wars)                                                  |
| **Program Issue(s)**   | #28315                                                                                                                         |
| **Code Location**      | `pkgs/id/apps/loomdeep/`                                                                                                       |
| **Drive Provenance**   | Raw games & genres essay (`1CugsgkniYeoTeDmWuqjV7NqkcL75WQd9_AMtB0ymr1g`) — programming/bot-war and colony-survival synthesis. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                   |

## Core Concept

Program an autonomous colony running on a shared memory ring. Either outcode a rival programmer in the competitive arena or sustain a deep subterranean settlement through escalating years of harsh winters.

## Mechanics

- **Shared Memory Ring:** Write compact instructions/policies controlling colony agents operating over a circular shared memory arena.
- **Dual Modes:** Competitive rival duel (arena) and long-horizon winter survival (settlement).
- **Multiplayer:** Declares `players` permission for head-to-head and collaborative ring programming.

## Features

- **Deterministic VM Replay:** Entire multi-year winter simulations or bot duels replay bit-for-bit from initial ring programs and seed.
- **Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/loomdeep` / `web/loomdeep-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `players`, `time.tick`
- **Graph Schema:** `id.loomdeep/v1` (program bytecode/source hash, memory-ring seed, winner/years-survived, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field          | Value / Target                           |
| -------------- | ---------------------------------------- |
| Purity / perms | `impure` (`players`, `time.tick`)        |
| Targets        | `roc-world`, `roc-web-wasm`, `roc-stdio` |
| Modes          | Rival arena + multi-winter settlement    |

## UX & Accessibility Rules

- Provide clear step/pause/inspect controls for debugging memory-ring instructions.
- Show readable ring diagnostics in text/line mode for screen readers and SSH sessions.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/loomdeep/`
- Manifest: `pkgs/id/apps/loomdeep/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
