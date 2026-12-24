---
created: 2026-12-20
last-modified: 2026-12-23
revision: 2
---

# AccessKit & ARIA Shadow Trees for Canvas UIs

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#28667, #28659, #27725, #28272`
- **Related Entries:** [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md), [`mml-webaudio-chiptune.md`](mml-webaudio-chiptune.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

AccessKit (cross-platform Rust accessibility tree library) and browser ARIA shadow-DOM projections expose structured semantic roles, labels, focus, and actions for custom-rendered `<canvas>` / WebGL / terminal applications that lack native DOM widgets.

## 2. Architecture / Mechanics / Specification

- **Retained Accessibility Tree:** Each frame (or on state diff), the renderer emits typed nodes (`button`, `listbox`, `gridcell`, `live_region`) with stable IDs, bounds, labels, and supported actions.
- **Platform Bridges:** AccessKit maps the same tree to Windows UIA, macOS NSAccessibility, Linux AT-SPI, and Android/iOS bridges; web hosts mirror nodes into visually hidden ARIA elements.
- **Keyboard & Focus Parity:** Tab order, roving tabindex, and screen-reader announcements remain synchronized with visual canvas coordinates.

## 3. State of the Art & Prior Art

- **Strengths:** First-class screen-reader support without sacrificing pixel-exact canvas/arcade rendering.
- **Pitfalls:** Unthrottled live-region announcements overwhelm users during 60 Hz gameplay; stale bounding boxes break touch-explore.

## 4. Related Entities for Recursive Discovery

- `ecs-archetype-rollback` (queued Pass 2 discovery) — deriving semantic UI diffs cleanly from ECS entity state.

## Supplemental: Relevance to `developing-today/code`

Maps directly to `#27725` (`id-render` portable kind mappings & AccessKit preview), `#28272`, `doc/roc-arcade-program/games/TEMPLATE.md` UX/accessibility guidelines (`356/370` apps in `pkgs/id/apps/` declare `platforms.line_mode = true`), and the cross-shell conformance gate in `pkgs/id/accessibility/` (`gate.py`, `fixtures.json`, with `3/370` apps — `chip8`, `copper-current`, `loom-loop` — currently declaring `[accessibility]` sections in `app.toml`).

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Updated stale 298-app count to `370` (`356/370` `platforms.line_mode = true`) and linked `pkgs/id/accessibility/` conformance gate and `[accessibility]` manifest declarations (`chip8`, `copper-current`, `loom-loop`).
