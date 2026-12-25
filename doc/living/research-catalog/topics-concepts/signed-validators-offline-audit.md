# Signed Validators & Offline `*` Audit Flags

- **Status:** `Active Baseline`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#20785`, `#28444`, `#27664`, `#27665`, `#28275`, `#28288`
- **Related Entries:** [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`STATUS-lane4-b009.md`](../STATUS-lane4-b009.md)
- **Last Updated:** `2026-12-21`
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

- Zero-knowledge proof of execution (zkVM / RISC Zero / SP1) for client-proven runs that reduce server replay cost.
- WebAssembly fuel/metering sandboxing (`wasmtime` fuel consumption and epoch interruption).
- Zanzibar / SpiceDB / OpenFGA ReBAC policies gating verified vs. `*`-flagged audit buckets.
- **Prior Art**: Comparable to RetroAchievements Hardcore vs. Softcore modes, deterministic lockstep replay servers, and verifiable computation.
- **Strengths**: Preserves full offline-first usability without sacrificing cryptographic integrity on authoritative leaderboards or state transitions.
- **Failure Modes & Limits**:
  - **Replay CPU DoS / Edge Limits**: Server-side WASM re-execution of long runs can exceed edge worker CPU budgets (e.g., Cloudflare `workerd` CPU ceilings), requiring deterministic **WebAssembly fuel/metering** caps and asynchronous offloading to dedicated container/queue workers for heavy simulations.
  - **Determinism Drift**: Floating-point NaN canonicalization, host-locale string sorting, or accidental wall-clock reads inside a validator break replay equivalence across x86_64, ARM64, and `wasm32`.
  - **Clock/Reconnect Forgery**: Offline `*` runs revalidated on reconnect must bound elapsed wall-clock claims against tick counts rather than trusting client timestamps.

## 3. State of the Art, Trade-Offs & Failure Modes

- **Content-Addressed Validator Pinning**: Each validator artifact is pinned by immutable object ID / SHA-256 (or BLAKE3) digest so neither client nor server can silently drift validator logic between recording and replay.
- **Deterministic Replay Sandbox**: Replay executes with zero ambient clock, network, or OS RNG access—every impure input is injected verbatim at its exact recorded tick/step.
- **Explicit Audit Partitioning (`*` Flag)**: Runs completed without live server authority carry an explicit `*` audit flag and route to separate leaderboard or audit buckets until replayed and verified.
- **Authorization & Policy Separation (ReBAC / Bucket Isolation)**: Treating verified vs. `*`-flagged submissions as distinct authorization/visibility scopes prevents unverified offline claims from polluting authoritative rankings or triggering downstream reward/entitlement grants before replay completes.
  A trust and authorization-boundary model for deterministic apps and games where score/state validators are pinned by content hash (or cryptographic signature). Servers and peers replay untrusted client input transcripts against the pinned validator with mocked impure inputs, while explicitly flagging offline or unverified runs with an audit marker (`*`) so verified and unverified records never silently mix.
- **Status:** `Active Baseline` (Refreshed in Lane 4 `b009`)
- Implemented in `pkgs/id-explorer/src/score-verifier.mjs` (tested by `pkgs/id-explorer/test/score-verifier.test.mjs`, `#28288`, Wave 3A) and documented in `doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/2026-12-18T12-50-07Z_design_m2a_run_logger_replay.md`.
- Super offline UX (`#27665`) marks disconnected runs with `*` and revalidates elapsed ticks/steps on reconnect.
- Super offline UX (`#27665`) marks disconnected runs with `*` and revalidates elapsed ticks/steps upon reconnect.
