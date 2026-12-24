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

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Linked existing `gopher-gemini-spartan.md` entry and synced multi-host parity counts (`312/370` apps) and `pkgs/id/apps/chess/app.toml` targets against `pkgs/id/apps/`.
