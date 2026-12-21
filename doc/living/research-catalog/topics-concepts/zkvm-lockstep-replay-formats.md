---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# zkVM Proofs vs Deterministic Lockstep Replay Formats

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#28669, #28659, #28438, #28444`
- **Related Entries:** [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md), [`wasi-preview2-component-model.md`](../protocols-standards/wasi-preview2-component-model.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Verifying that a claimed game score or simulation outcome came honestly from running canonical rules can be done either by re-executing a compact deterministic input log (lockstep replay) or by verifying a succinct zero-knowledge proof generated inside a zkVM (e.g., RISC Zero, SP1).

## 2. Architecture / Mechanics / Specification

- **Deterministic Lockstep Replay:** Record `(seed, validator_id, tick_inputs[], mocked_impure_io[])`. Any verifier executes the pure rules CPU-fast (often >100x real time) and checks `stateHash`.
- **zkVM Proof:** Prover executes the pure program inside a provable ISA and publishes a succinct receipt (`O(100 KB)`), letting verifiers confirm validity in milliseconds without re-running hours-long games.
- **Hybrid Trust Model:** Lockstep replays stay free, transparent, and inspectable (powering multi-ghost overlays); zkVMs are optional escalation for extremely long/expensive runs.

## 3. State of the Art & Prior Art

- **Cost Trade-off:** Today, zkVM proving is orders of magnitude slower/costlier than CPU re-execution (seconds-to-minutes on GPU/cluster), whereas pure Wasm/Roc lockstep replays verify in milliseconds for typical arcade sessions.
- **Privacy Bonus:** zkVMs allow proving a score/solution exists without disclosing secret inputs (useful for puzzle/word games).

## 4. Related Entities for Recursive Discovery

- `content-addressed-bao-merkle` (queued Pass 2 discovery) — streaming partial/checkpointed replay logs.
- `ecs-archetype-rollback` (queued Pass 2 discovery) — snapshot-friendly fixed-order simulation layouts.

## Supplemental: Relevance to `developing-today/code`

Directly supports `#28438` (`id.run/v1` side-effect-free fast replay with mocked impure inputs), `#28444` (signed validators & peer-hosted replay verification), and `pkgs/id-explorer/` (`replay-viewer.mjs`, `score-verifier.mjs`).

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
