# `id.leaderboard/v1` Trust-Provenance Standings

- **Status:** `Active Baseline`
- **Category:** `protocol-standard` (Lane 1 — Games & Engines)
- **Tracking Issue(s):** `#20785`, `#27664`, `#27700`, `#27962`, `#28437`, `#28438`
- **Related Entries:** [`id-run-v1.md`](id-run-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-25`

## 1. Overview

`id.leaderboard/v1` is the canonical multi-scope trust-provenance standings protocol for ROC Arcade (`#28437`) and `id-launchpad` (`#27664`, `#27700`). Rather than treating all submitted scores as equally trustworthy, the protocol separates verified and audited runs from self-reported and offline runs, enforces fail-closed persistence semantics on Cloudflare D1, and provides deterministic multi-shard top-K merging (`mergeShardStandings`) alongside moderation/opt-out watermarks.

## 2. Endpoint, Vocabulary & Protocol Contract

- **Serving Route**: `/try/league/api?scope=<app>` (`pkgs/id-explorer/src/league.mjs`), verified HTTP 200 at `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway`.
- **Strict Trust-Provenance Vocabulary (`league.mjs`)**:
  - `TRUST_LEVELS`: `audited`, `verified`, `self_reported`, `offline`.
  - `TRUST_FILTERS`: `verified_tier`, `verified`, `audited`, `self_reported`, `offline`, `step_assisted`, `all`.
  - `MODES`: `continuous`, `next_tick`.
  - `FILTERS`: `global`, `friends`, `mine`.
  - Client score claims never self-upgrade trust (`FORBIDDEN_SCORE_KEYS` stripped).
- **Disjoint Offline Buckets**: `offlinePlain` (self-reported offline runs without deterministic step-replay verification) and `offlineStep` (offline runs accompanied by deterministic step/input logs suitable for verifier replay) remain strictly partitioned so unverified plain submissions never displace step-verified standings.
- **Canonical Pool Alias Exclusion (`pkgs/id-explorer/src/pool-id.mjs`)**: Blocks 8 `POOL_EXCLUDED_IDS` (`pool`, `super-backroom-pool`, `backroom-pool`, `super-pool`, `pool-table`, `backroom-pool-table`, `super-pool-table`, `super-backroom-pool-table`) with invisible-character stripping, up to `MAX_PERCENT_DECODE_ROUNDS = 16` percent-decode passes (fail-closed on residual `%` in strict mode), and NFD/NFKC normalization while permitting distinct scoped apps such as `pool-chemistry`.

## 3. Failure Semantics & Data Integrity

| Failure Point                             | Protocol Behavior                                                                 | Client / UI Expectation                                                                                              |
| :---------------------------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------- |
| **Pre-commit D1 / `runs_public` failure** | **Fail closed** with HTTP `503` (never silently accepts or fabricates a `runId`)  | Retry with exponential backoff; retain local run payload                                                             |
| **Post-commit standings read failure**    | Return accepted `runId` alongside explicit **`standingsUnavailable: true`** flag  | Confirm run persistence to player; render honest "standings temporarily unavailable" state instead of an empty board |
| **Multi-shard aggregation**               | **`mergeShardStandings`** deterministic top-K merge with total tie-break ordering | Identical standings order regardless of shard response arrival order                                                 |

## 4. Performance Profile, Indexing & Caching

- **Composite D1 Indexes (`#27962`)**: `runsPublicSchemaSql` in `pkgs/id-explorer/src/runs.mjs` creates composite board index `runs_public_board ON runs_public(app_id, settings_hash, trust, replayed, offline, score DESC)` and partial rank index `runs_public_board_rank ON runs_public(app_id, settings_hash, score DESC, updated_at ASC) WHERE status='ended' AND score IS NOT NULL`, addressing the earlier unindexed warm D1 `N=2000` p95 (`50–158 ms`).
- **Bounded Board Cache (`league.mjs`)**: Maintains a per-storage/per-DB board cache (`BOARD_CACHE_TTL_MS = 5000`, `BOARD_CACHE_MAX_ENTRIES = 128`, invalidated by `invalidateLeagueCache`).
- **Shard Merge Scaling**: `mergeShardStandings` bounds memory and sort cost to `O(S * K log(S * K))` for `S` shards and top-`K` entries per bucket, keeping Worker CPU time within Cloudflare Workers limits.
- **Async Replay Decoupling**: For high-frequency 60 Hz arcade catalogs, leaderboard ingestion stays decoupled from synchronous WASM replay verification via queued workers.

## 5. State of the Art, Prior Art & Verification Checklist

Comparable to Speedrun.com verified leaderboards, Steam Leaderboards, and RetroAchievements Hardcore vs. Softcore splits. Explicit trust provenance prevents unverified offline or tampered client submissions from polluting verified tiers while keeping offline play rewarding.

1. **Deterministic Input Capture**: Arcade titles targeting `offlineStep` should step simulation on a fixed tick (e.g., 60 Hz) and serialize quantized input events rather than wall-clock deltas or display refresh rates.
2. **Contract Regression Tests**: Assert (a) `503` fail-closed behavior on pre-commit D1 faults, (b) `standingsUnavailable: true` honesty on post-commit read faults, (c) disjointness of `offlinePlain` and `offlineStep`, and (d) deterministic tie-breaking in `mergeShardStandings`.
3. **Post-Index Benchmarking (`#27962`)**: Re-benchmark warm `N=2000` and `N=20000` D1 p95 latency against the deployed `runs_public_board` / `runs_public_board_rank` indexes.

## 6. Related Entities & Repository References

- **Recursive Discovery**: Top-K distributed merge algorithms & deterministic tie-breaking by `(score, verified_at, run_id)`; anti-cheat replay verification & GGRS `SyncTestSession` determinism checks; RetroAchievements Hardcore vs. Softcore trust tiers.
- **Design Record**: [M2b Leaderboards Design Record](../../../2026-12-19T01-09-31Z_design_m2b_leaderboards/README.md)
- **Implementation**: `pkgs/id-explorer/src/league.mjs`, `pkgs/id-explorer/src/pool-id.mjs`, `pkgs/id-explorer/src/runs.mjs`, `pkgs/id-explorer/player/club/app-services.mjs`
- **Live Endpoint**: `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway`
- **Tracking Issues**: `#20785`, `#27664`, `#27700`, `#27962`, `#28437`, `#28438`
