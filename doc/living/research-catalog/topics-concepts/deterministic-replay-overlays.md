# Deterministic Replay Overlays

- **Status:** `Active Baseline`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#28438`, `#27664`
- **Related Entries:** [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Stacked multi-attempt and multi-player replay overlays render dozens or hundreds of historical runs simultaneously inside a game viewport (e.g., Super Meat Boy death replays, Trackmania ghosts), allowing players to diagnose failure points and learn optimal lines visually.

## 2. Architecture / Mechanics / Specification

- Pure deterministic simulation driven by `(seed, input_stream[])` with fixed timestep ticks.
- Optional periodic keyframe snapshots accelerate timeline scrubbing/seeking without full re-simulation from tick 0.
- User controls: play/pause, playback speed multiplier, ghost opacity/filtering, attempt selection.

## 3. State of the Art & Prior Art

Popularized by Super Meat Boy, Trackmania, Celeste, and CelesteNET/ghost mods. Strengths: dramatic feedback loop for precision/puzzle/roguelike games. Limits: non-determinism across float math or build versions causes ghost desync.

## 4. Related Entities for Recursive Discovery

- Keyframe delta compression for replay scrubbing
- Fixed-point arithmetic for cross-platform determinism

## Supplemental: Relevance to `developing-today/code`

- Explicit mandate in `#28438` (Spec 1/3).
- `pkgs/id/packages/id-replay-overlay/` (pure Roc package on `main`, exporting `Overlay` with canonical JSON schema `"id.replay-overlay/v1"` and fixed-point playback controls) and `pkgs/id-explorer/player/replay-viewer.mjs` provide the foundation, with 10 apps referencing replay overlays in `pkgs/id/apps/*/app.toml` (`arc-sling`, `axiom-blocks`, `chain-blobs`, `chomper-maze`, `daily-lexicon`, `echo-spire`, `ghost-armada`, `orb-merge`, `stix-slice`, `tetromino-well`).
