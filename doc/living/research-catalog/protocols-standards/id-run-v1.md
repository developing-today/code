# `id.run/v1` Run Log & Replay Envelope

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27664`, `#28438`, `#28275`
- **Related Entries:** [`id-leaderboard-v1.md`](id-leaderboard-v1.md), [`deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

`id.run/v1` is the canonical schema for recording deterministic game and interactive app runs, capturing initial seeds, build hashes, host controls, input transcripts, periodic state digests, and consent flags.

## 2. Architecture / Mechanics / Specification

- Format tags (`pkgs/id/examples/roc-web-wasm/web/live-session.mjs`): `RUN_FORMAT = "id.run/v1"`, `RUN_EXPORT_FORMAT = "id.run.export/v1"`, and `RUN_PACK_FORMAT = "id.run-pack/v1"`.
- Distinguishes manual stepping (`next_tick`) from real-time play (`play`), recording `seed`, `buildSha256`, `stateHash`, `settings_hash`, and ordered frames across the 10 `RUN_FRAME_KINDS` (`start`, `pause`, `resume`, `restart`, `input`, `tick`, `setting`, `host_event`, `checkpoint`, `end`).
- Envelope & batch limits: `RUN_MAX_FRAMES = 32768`, `RUN_MAX_BYTES = 16 MiB`, `RUN_MAX_FRAME_BYTES = 1 MiB`, and `RUN_CHECKPOINT_STRIDE = 64` (`live-session.mjs`); backend caps in `pkgs/id-explorer/src/runs.mjs` enforce `MAX_HEADER_REQUEST_BYTES = 64 KiB`, `MAX_BATCH_REQUEST_BYTES = 1 MiB`, `MAX_FRAMES_PER_BATCH = 1024`, `MAX_OWNER_RUNS = 200`, and `MAX_OWNER_BYTES = 128 MiB`.
- Served at `/try/runs` (`runsInternal = "/internal/player-runs"`), stored in per-owner DO SQLite (`run_heads`, `run_batches`, and client-inaccessible `run_attestations`) with R2 `GRAPH_BLOBS` offload for batches `> 4096 B` (`INLINE_BATCH_LIMIT`), consent-gated publication to D1 `runs_public`/public graph `app.run.v1`, and `poolGuard` exclusion (`pool_has_no_score`).

## 3. State of the Art & Prior Art

Comparable to TAS (tool-assisted speedrun) movie formats (`.fm2`, `.bk2`), StarCraft/Age of Empires lockstep replays, and Doom `.lmp` demos. Strengths: tiny byte footprint, cryptographic tamper resistance, exact step-seek playback. Limits: build-version drift breaks naive replay without archived validator WASM modules.

## 4. Related Entities for Recursive Discovery

- TAS input movie formats (`.fm2`/`.bk2`)
- Deterministic floating-point / fixed-point math

## Supplemental: Relevance to `developing-today/code`

- Implemented in M2a (`doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/`), `pkgs/id-explorer/src/runs.mjs`, `pkgs/id-explorer/player/replay-viewer.mjs`, `pkgs/id-explorer/src/score-verifier.mjs`, and `pkgs/id/examples/roc-web-wasm/web/live-session.mjs`.
- Super coverage: `superBoards` in `pkgs/id-explorer/player/club/app-services.mjs` registers `lanterns` and `rally` as Super native JS-reducer boards, while `JS_REDUCERS` in `pkgs/id-explorer/src/runs.mjs` currently wires `rally` (`rallyGame`); expanding full run-logger/verifier coverage across remaining Super cabinets is tracked under `#27664`.
