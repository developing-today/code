# Signed Validators & Offline `*` Audit Flags

- **Status:** `Active Baseline`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#20785`, `#27664`, `#27665`, `#28275`, `#28288`, `#28444`
- **Related Entries:** [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md), [`offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md)
- **Last Updated:** `2026-12-26`

## 1. Overview

A trust and authorization-boundary model for deterministic apps and games where score/state validators are pinned by content hash (or cryptographic signature). Servers and peers replay untrusted client input transcripts against the pinned validator with mocked impure inputs, while explicitly flagging offline or unverified runs with an audit marker (`*`) so verified and unverified records never silently mix.

## 2. Architecture / Mechanics / Specification

- **Content-Addressed Validator Pinning:** Each validator artifact is pinned by immutable object ID / SHA-256 (or BLAKE3) digest so neither client nor server can silently drift validator logic between recording and replay.
- **Deterministic Replay Sandbox:** Replay executes with zero ambient clock, network, or OS RNG access — every impure input is injected verbatim at its exact recorded tick/step.
- **Explicit Audit Partitioning (`*` Flag):** Runs completed without live server authority carry an explicit `*` audit flag and route to separate leaderboard or audit buckets until replayed and verified.
- **Authorization & Policy Separation (ReBAC / Bucket Isolation):** Treating verified vs. `*`-flagged submissions as distinct authorization/visibility scopes prevents unverified offline claims from polluting authoritative rankings or triggering downstream reward/entitlement grants before replay completes.

## 3. State of the Art, Trade-Offs & Failure Modes

- **Prior Art:** Comparable to RetroAchievements Hardcore vs. Softcore modes, deterministic lockstep replay servers, and verifiable computation.
- **Strengths:** Preserves full offline-first usability without sacrificing cryptographic integrity on authoritative leaderboards or state transitions.
- **Failure Modes & Limits:**
  - **Replay CPU DoS / Edge Limits:** Server-side WASM re-execution of long runs can exceed edge worker CPU budgets (e.g., Cloudflare `workerd` CPU ceilings), requiring deterministic **WebAssembly fuel/metering** caps and asynchronous offloading to dedicated container/queue workers for heavy simulations.
  - **Determinism Drift:** Floating-point NaN canonicalization, host-locale string sorting, or accidental wall-clock reads inside a validator break replay equivalence across x86_64, ARM64, and `wasm32`.
  - **Clock/Reconnect Forgery:** Offline `*` runs revalidated on reconnect must bound elapsed wall-clock claims against tick counts rather than trusting client timestamps.

## 4. Related Entities for Recursive Discovery

- Zero-knowledge proof of execution (zkVM / RISC Zero / SP1) for client-proven runs that reduce server replay cost.
- WebAssembly fuel/metering sandboxing (`wasmtime` fuel consumption and epoch interruption).
- Zanzibar / SpiceDB / OpenFGA ReBAC policies gating verified vs. `*`-flagged audit buckets.

## Supplemental: Relevance to `developing-today/code`

- Implemented in `pkgs/id-explorer/src/score-verifier.mjs` (tested by `pkgs/id-explorer/test/score-verifier.test.mjs`, `#28288`, Wave 3A) and documented in `doc/2026-12-18T12-50-07Z_design_m2a_run_logger_replay/2026-12-18T12-50-07Z_design_m2a_run_logger_replay.md`.
- Super offline UX (`#27665`) marks disconnected runs with `*` and revalidates elapsed ticks/steps on reconnect.
