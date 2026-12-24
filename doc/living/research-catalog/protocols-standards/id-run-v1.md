# `id.run/v1` Run Log & Replay Envelope

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27664`, `#28438`, `#28275`
- **Related Entries:** [`id-leaderboard-v1.md`](id-leaderboard-v1.md), [`deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`id.run/v1` is the canonical schema for recording deterministic game and interactive app runs, capturing initial seeds, build hashes, host controls, input transcripts, periodic state digests, and consent flags.

## 2. Architecture / Mechanics / Specification

- Distinguishes manual stepping (`next_tick`) from real-time play (`play`).
- Records `seed`, `buildSha256`, `stateHash`, settings, pause/resume/restart frames, and ordered inputs.
- Stored in per-owner DO + R2 `GRAPH_BLOBS`, with consent-gated publication to D1 `runs_public`/`app.run.v1`.

## 3. State of the Art & Prior Art

Comparable to TAS (tool-assisted speedrun) movie formats (`.fm2`, `.bk2`), StarCraft/Age of Empires lockstep replays, and Doom `.lmp` demos. Strengths: tiny byte footprint, cryptographic tamper resistance, exact step-seek playback. Limits: build-version drift breaks naive replay without archived validator WASM modules.

## 4. Related Entities for Recursive Discovery

- TAS input movie formats (`.fm2`/`.bk2`)
- Deterministic floating-point / fixed-point math

## Supplemental: Relevance to `developing-today/code`

- Implemented in M2a (`doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/`), `pkgs/id-explorer/src/runs.mjs`, `pkgs/id-explorer/player/replay-viewer.mjs`, and `pkgs/id-explorer/src/score-verifier.mjs`.
- Gap: among Super arcade cabinets, only Comet Rally initially integrated the full SDK; expanding coverage across all games is tracked under `#27664`.
