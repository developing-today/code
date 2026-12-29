# Chess (with Checkers Flip Table) (`chess`)

> Canonical per-game specification for `#28437` and `#28315`.

> **Manifest Description:** A Roc world chess game against a deliberately weak AI.

## Metadata

| Field                  | Value                                                                                                                                                                                                                                                                                                     |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slug**               | `chess`                                                                                                                                                                                                                                                                                                   |
| **Title**              | Chess (with Checkers Flip Table)                                                                                                                                                                                                                                                                          |
| **Status**             | `implemented-on-main`                                                                                                                                                                                                                                                                                     |
| **Type**               | `game`                                                                                                                                                                                                                                                                                                    |
| **Genre / Tags / Era** | Classic board game / strategy; turn-based, multi-host, persistent-world, AI; classic-tabletop                                                                                                                                                                                                             |
| **Catalog Issue(s)**   | #28437, #28443 (Spec 2 Super backroom chess/checkers flip table), #28449 (Set 4)                                                                                                                                                                                                                          |
| **Program Issue(s)**   | #27657, #28315, #28318 (multi-host protocol parity)                                                                                                                                                                                                                                                       |
| **Code Location**      | `pkgs/id/apps/chess/ and pkgs/id-explorer/super/backroom.mjs`                                                                                                                                                                                                                                             |
| **Drive Provenance**   | Launchpad/Super feedback (`1TuxeCX6uve_iTQhUVsXLz2oGrQPeq554mqS75AS3dnc`, lines 81 & 85) — two chairs determine black/white perspective (remove redundant view-flip button); Flip Table switches between persistent Chess and persistent Checkers boards while recording every flip and move in ID Graph. |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                                                                                                                                                                                              |

## Core Concept

Classic chess app supporting eight target surfaces (including telnet, SSH, Gopher, and Gemini) and a deliberately weak built-in AI, plus a persistent shared backroom table in Super World. Per Drive feedback, the physical seating determines board orientation (two chairs: black/white), while the Flip Table button toggles between persistent Chess and Checkers states with every move, flip, and reset recorded.

## Mechanics

- **Standard Chess Rules:** Legal move validation, check/checkmate/stalemate handling, and weak AI opponent for solo play.
- **Super Backroom Seating:** Sitting in Chair A or Chair B determines board perspective automatically (eliminating the redundant black/white flip button).
- **Chess/Checkers Flip Table:** Flipping the physical table switches to Checkers while preserving both boards independently; flipping back restores the exact paused Chess position.

## Features

- **Widest Protocol Matrix on `main`:** Supports `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`).
- **Graph History Target:** Record every move, player ID, board flip, and reset as queryable ID Graph objects.

## Tech & Protocol Contracts

- **`app.toml` Targets:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface / Line Mode:** `screen` / `True`
- **Web Route / Wasm Bundle:** `/chess` / `web/chess-web.wasm`
- **Purity & Permissions:** `impure` · permissions: `players`
- **Graph Schema:** `id.chess/v1` (move algebraic/UCI log, board-mode flip event `chess|checkers`, chair assignment, player ID, validator ID)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field              | Value / Target                                                                                                  |
| ------------------ | --------------------------------------------------------------------------------------------------------------- |
| Supported surfaces | `8` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) |
| Purity / perms     | `impure` (`players`)                                                                                            |
| Dual-board state   | Independent persistent Chess + Checkers positions                                                               |

## UX & Accessibility Rules

- Full Unicode/ASCII algebraic notation for screen readers and BBS/SSH terminals.
- Seat-based orientation in Super; clear confirmation on board reset; never erase the hidden board when flipping.

## Code, Tests & Assets Links

- Source: `pkgs/id/apps/chess/ and pkgs/id-explorer/super/backroom.mjs`
- Manifest: `pkgs/id/apps/chess/app.toml` (on `main`)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
