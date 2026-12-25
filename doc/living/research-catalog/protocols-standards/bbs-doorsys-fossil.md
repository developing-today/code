---
created: 2026-12-20
last-modified: 2026-12-23
revision: 2
---

# BBS DOOR.SYS Dropfiles & Fossil Drivers

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#28667, #28659, #28318`
- **Related Entries:** [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`mml-webaudio-chiptune.md`](../software-tools/mml-webaudio-chiptune.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

`DOOR.SYS` (52-line classic BBS dropfile format) and Fossil serial drivers are historic multi-user bulletin-board contracts that allowed external turn-based games ('door games') to launch over telnet/SSH/modem sessions with zero tight coupling to the host BBS.

## 2. Architecture / Mechanics / Specification

- **Dropfile Metadata:** Passes caller alias, node number, remaining time budget, ANSI/color capability, terminal rows/cols, security level, and connection handle via a plain text descriptor.
- **Turn-Based Resilience:** Classic door games (e.g., LORD, TradeWars 2002) persist per-user turn state on disk and render cleanly over 80x24 ANSI/ASCII terminals.
- **Modern Equivalent:** Line-mode `stdin`/`stdout` over SSH/telnet with explicit terminal-size (`NAWS`) and capability negotiation.

## 3. State of the Art & Prior Art

- **Strengths:** Ultra-low bandwidth, instant accessibility on retro hardware and screen readers, complete host-to-game decoupling.
- **Limitations:** Legacy CP437 encodings, lacking cryptographic identity unless wrapped by modern SSH/Iroh authentication.

## 4. Related Entities for Recursive Discovery

- [`gopher-gemini-spartan.md`](gopher-gemini-spartan.md) — hypertext-minimal document protocols complementing telnet/SSH doors.

## Supplemental: Relevance to `developing-today/code`

Directly informs `#28317` (80s/90s BBS door suite), `#28318` (multi-host protocol parity across `pkgs/id/apps/*/app.toml`, where `312/370` apps declare `roc-telnet`, `roc-ssh`, `roc-gopher`, `roc-gemini`, and `roc-html`), and `pkgs/id/apps/chess/` (declaring all 8 targets: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, with `line_mode = true`). See `doc/roc-arcade-program/research/01-classic-arcade-consoles-retro.md`.

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- r2 (2026-12-20): Upgraded to `Deep Research Complete` in Lane 1 Batch 006 with Synchronet v3.20 / FOSSIL verification, security/control-byte hygiene, and `#28317`/`#28318` parity mapping.
- [Synchronet v3.20 Release Notes (31-line & 52-line `DOOR.SYS` support, Mar 2025)](https://www.synchro.net/docs/v320_new.txt)
- [Synchronet Linux DOSEMU & FOSSIL Driver How-To](https://github.com/kvadevack/synchronet/blob/master/docs/linux-dosemu-howto.txt)
- [r/bbs — 52-Line `DOOR.SYS` & FOSSIL Driver Compatibility Notes (Sept 2025)](https://www.reddit.com/r/bbs/comments/1nmy2dy/release_judge_dredd_bbs_door_game/)
- Repository Context: `doc/roc-arcade-program/research/01-classic-arcade-consoles-retro.md`, `pkgs/id/apps/chess/`

## 5. Primary Sources & Repository References

- **Multi-Host Protocol Parity (`#28318`)**: `pkgs/id/apps/chess/` already proves the multi-host pattern across `roc-telnet`, `roc-ssh`, `roc-gopher`, `roc-gemini`, and `roc-html`. Standardizing a single minimal session descriptor (modeled on `DOOR.SYS`'s clean decoupling) accelerates scaling protocol parity from 12/145 toward 100+ ROC Arcade titles.
- **80s/90s BBS Door Suite (`#28317`)**: Turn-based asynchronous door games (daily turn budgets, ANSI leaderboards, shared world state) map directly to `id.leaderboard/v1` and offline-resilient `id-store` persistence.

## 4. Relevance to `developing-today/code` (`#28317`, `#28318`, `#28437`)

- **Strengths**: Ultra-low bandwidth (bytes per turn), zero client install, natural screen-reader compatibility when ASCII/line-mode is offered, and clean process-boundary isolation between BBS host and game logic.
- **Classic Failure Modes to Avoid**:
  - _Dropfile Dialect Drift_: Games expecting 52-line `DOOR.SYS` fail on 31-line files (and vice versa), requiring explicit schema versioning (`v: 1`) in modern dropfile/session contracts.
  - _CP437 / ANSI Escape Injection_: Unsanitized player aliases or chat messages containing raw ESC (`0x1b`) sequences can hijack terminal titles or corrupt layouts; strip or escape control bytes before rendering.
  - _No Native Identity_: Classic BBS handles relied on trusted local accounts; modern `roc-ssh` / `id` doors bind player turns to SSH public keys or `id` cryptographic identities.

## 3. Architectural Strengths, Failure Modes & Security Lessons

| Layer                        | Classic BBS (`DOOR.SYS` + FOSSIL)                                                                                                                                                              | Modern `developing-today/code` Equivalent (`roc-ssh` / `roc-telnet` / `id`)                                                |
| :--------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------- |
| **Session Descriptor**       | Plain-text `DOOR.SYS` in node directory (31-line GAP original or 52-line extended): caller alias, node #, time remaining, ANSI/color flag, screen rows, security level, COM port / locked baud | Environment/JSON session header (`wants` / `world.info` + SSH/Telnet `NAWS` terminal dimensions + `TERM` color capability) |
| **I/O Transport**            | FOSSIL INT 14h interrupt driver (buffered serial/socket I/O over Telnet/DOSEMU2)                                                                                                               | Line-mode or raw `stdin`/`stdout` over SSH, Telnet, or WebSocket terminal                                                  |
| **Character Set & Layout**   | CP437 box-drawing + 16-color ANSI SGR on `80x24` grid                                                                                                                                          | UTF-8 box-drawing + ANSI 16/256-color with ASCII fallback for screen readers & retro terminals                             |
| **Persistence & Multi-User** | Daily turn budgets & shared flat-file/record-locked world state on disk                                                                                                                        | SQLite `id-store` / D1 turn state with optimistic concurrency and cryptographic player identity                            |

## 2. Dropfile & Transport Mechanics

`DOOR.SYS` (both the original GAP 31-line format and the extended **52-line** format) and **FOSSIL** (Fido/Opus/SEAdog Standard Interface Layer) serial drivers formed the portable host-to-game ABI of 1980s–1990s BBS "door games" (_Legend of the Red Dragon_, _TradeWars 2002_, _BRE_). Modern open-source BBS hosts like **Synchronet v3.20** ([March 2025 release notes](https://www.synchro.net/docs/v320_new.txt)) still ship native 31-line and 52-line `DOOR.SYS` dropfile generation plus `DOSEMU2` + FOSSIL bridges ([Synchronet Linux/DOSEMU How-To](https://github.com/kvadevack/synchronet/blob/master/docs/linux-dosemu-howto.txt)). For `developing-today/code`, the `DOOR.SYS` pattern provides a battle-tested model for **zero-coupling multi-host game execution** across `roc-telnet`, `roc-ssh`, `roc-gopher`, `roc-gemini`, and `roc-html` (`#28317`, `#28318`).

## 1. Executive Summary

- **Status:** `Deep Research Complete`
- **Category:** `protocol-standard` (Lane 1 — Games & Engines)
- **Tracking Issue(s):** `#20785`, `#28317`, `#28318`, `#28437`, `#28659`, `#28667`
- **Related Entries:** [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`mml-webaudio-chiptune.md`](../software-tools/mml-webaudio-chiptune.md), [`gopher-gemini-spartan-text-games.md`](gopher-gemini-spartan-text-games.md)

# BBS `DOOR.SYS` Dropfiles, FOSSIL Drivers & Multi-Host Terminal Door Parity

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Linked existing `gopher-gemini-spartan.md` entry and synced multi-host parity counts (`312/370` apps) and `pkgs/id/apps/chess/app.toml` targets against `pkgs/id/apps/`.
- **Next Refresh:** `2027-03-20`
