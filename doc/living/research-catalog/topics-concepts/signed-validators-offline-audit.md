# Signed Validators & Offline `*` Audit Flags

- **Status:** `Active Baseline`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#28444`, `#27664`, `#27665`, `#28275`
- **Related Entries:** [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

A trust model for deterministic apps where score/state validators are pinned by content hash (or cryptographic signature), enabling servers and peers to replay untrusted client transcripts with mocked impure inputs and explicitly flag offline/unverified runs (`*`).

## 2. Architecture / Mechanics / Specification

- Validator artifact pinned by object ID / SHA-256 digest.
- Replay executes with zero real clock/network/RNG access — impure inputs are injected verbatim on their exact recorded tick.
- Runs completed without server authority carry an explicit `*` audit flag and route to separate leaderboard buckets until validated.

## 3. State of the Art & Prior Art

Comparable to RetroAchievements Hardcore vs Softcore, verifiable computation, and deterministic server-side game validation. Strengths: allows full offline play without compromising verified leaderboards. Limits: CPU cost of server-side WASM re-execution requires work-budget caps (`workerd` limits) and offloading to containers/queues for heavy games.

## 4. Related Entities for Recursive Discovery

- Zero-knowledge proof of game execution (zkVM / RISC Zero / SP1)
- WebAssembly fuel/metering sandboxing

## Supplemental: Relevance to `developing-today/code`

- Implemented in `pkgs/id-explorer/src/score-verifier.mjs` (tested by `pkgs/id-explorer/test/score-verifier.test.mjs`, `#28288`, Wave 3A) and documented in `doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/2026-12-18T12-50-07Z_design_m2a_run_logger_replay.md`.
- Super offline UX (`#27665`) marks disconnected runs with `*` and revalidates elapsed ticks/steps on reconnect.
