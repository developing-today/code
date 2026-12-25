# Comet Rally (`comet-rally`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** Race two computer pilots through gates, debris and boost pads.

## Metadata

| Field                  | Value                                                                                                                                                                                                                                                                                          |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `comet-rally`                                                                                                                                                                                                                                                                                  |
| **Title**              | Comet Rally                                                                                                                                                                                                                                                                                    |
| **Status**             | `implemented-on-main`                                                                                                                                                                                                                                                                          |
| **Type**               | `game`                                                                                                                                                                                                                                                                                         |
| **Genre / Tags / Era** | Arcade racing / time-trial; speed, boost-pads, gates, ghost-replay; modern-arcade-revival                                                                                                                                                                                                      |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5), #28438 (replay/leaderboard bar), #28443 (Super SDK integration)                                                                                                                                                                                                        |
| **Program Issue(s)**   | #28315, #27664 (SDK reference integration — sole live leaderboard/recording reference today)                                                                                                                                                                                                   |
| **Code Location**      | `pkgs/id/apps/comet-rally/`                                                                                                                                                                                                                                                                    |
| **Drive Provenance**   | Baseline Super/warehouse spec (`1BaVg2Q7_RGFIbxw2ObwsYUhuToUq86xcZM6MLc_u6mM`); Launchpad/Super feedback (`1TuxeCX6uve_iTQhUVsXLz2oGrQPeq554mqS75AS3dnc`) — reference game for distinct start/pause/resume/restart/next-tick frames, header settings, and double-verified replay leaderboards. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                                                                                                                                                                                   |

## Core Concept

High-speed top-down comet racing against two computer pilots through sequential gates, asteroid debris fields, and boost pads. Comet Rally is the canonical reference title for the Super Arcade recording SDK: it exercises deterministic frame-by-frame input capture, live verification, double-verification on replay, and top-10 personal-best standings.

## Mechanics

- **Controls:** Steer left/right, accelerate/brake, pause/resume, restart, and single-step next-tick (via Super SDK frame header).
- **Core Loop:** Launch from grid, thread sequential race gates in order while dodging floating debris and hitting boost pads to shave split times against two deterministic AI pilots.
- **Win/Loss:** Finish all laps across the gate sequence; fastest verified elapsed tick count wins.
- **Determinism:** Fixed-tick simulation driven purely by recorded player inputs and seeded track/debris parameters; AI pilots derive actions deterministically from tick state.

## Features

- **Reference SDK Integration:** Only game on `main` currently wired end-to-end to the Super Arcade SDK (distinct start, pause, resume, restart, and next-tick frames; settings menu in header; double-verification path).
- **Leaderboard:** Top-10 personal bests currently stored in the single Durable Object SQLite (migration to ID Graph objects and generic boards framework tracked under `#27664`).
- **Replay Overlay Target:** Supports side-by-side ghost comparison with prior personal bests and rival verified runs.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Default Surface / Line Mode:** `text` / `True`
- **Web Route / Wasm Bundle:** `/comet-rally` / `web/comet-rally-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `time.tick`
- **Graph Schema:** `id.comet-rally/v1` (target graph record: run transcript, validator object ID, elapsed ticks, gate splits, offline flag, signature)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field                        | Value / Target                                                               |
| ---------------------------- | ---------------------------------------------------------------------------- |
| Opponents                    | 2 deterministic computer pilots                                              |
| Leaderboard cap (current DO) | Top 10 personal bests (`#27664` generalizes to signed ID Graph boards)       |
| Input/tick cadence           | Deterministic fixed tick (`time.tick`), batched per tick on hosted rooms     |
| Local apply latency          | `< 1 ms` local step; `10 ms` same-metro authoritative room target (`#28444`) |
| Replay verification          | Double-verified input transcript; offline runs flagged unverified            |

## UX & Accessibility Rules

- Must keep Start/Pause/Resume/Restart/Next-Tick controls legible in the cabinet header across phone, desktop, and fullscreen.
- Record and display exact validator version ID alongside every leaderboard entry so historical physics changes never silently invalidate or mis-sort old times.
- Provide high-contrast gate/debris silhouettes and keyboard-only + touch steering.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/comet-rally/`
- Manifest: `pkgs/id/apps/comet-rally/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
